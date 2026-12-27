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

private val priorities = listOf("", "A", "B", "C", "D", "E")
private fun List<TaskRow>.tags(prefix: String) = flatMap { it.tags.split(" ") }.filter { it.startsWith(prefix) }.distinct().sorted()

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
        TextKey.PROJECT to "Project", TextKey.CONTEXT to "Context", TextKey.DESCRIPTION to "Description")
    ModalBottomSheet(close) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.marginAndroid)) {
            Text("Filter", style = Styles.uiSection)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                mapOf(TextKey.ALL to "All", TextKey.INCOMPLETE to "To do", TextKey.COMPLETED to "Done").forEach { (key, title) ->
                    FilterChip(options.status == key, { options.status = key }, { Text(title) })
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ChoiceMenu("Priority", priorities.associateWith { it.ifEmpty { "All" } }) { options.priority = it }
                TaskFilter("Project", rows.tags("+")) { options.project = it }
                TaskFilter("Context", rows.tags("@")) { options.context = it }
                TaskFilter("Due date", rows.map { it.due }.filter(String::isNotBlank).distinct().sorted()) { options.due = it }
            }
            FilterChips(options.filters)
            Text("Sort by", style = Styles.uiSection)
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceMenu(sort.getValue(options.sort), sort) { options.sort = it }
                IconButton({ options.reverse = !options.reverse }) {
                    PixelIcon(if (options.reverse) "arrow-down" else "arrow-up", "Reverse")
                }
            }
            Button(close, Modifier.align(Alignment.End)) { Text("Done") }
        }
    }
}

@Composable
private fun TaskFilter(title: String, values: List<String>, pick: (String) -> Unit) {
    if (values.isNotEmpty()) ChoiceMenu(title, mapOf("" to "All") + values.associateWith { it }, pick)
}

@Composable
fun NewTask(page: Page, rows: List<TaskRow>, close: () -> Unit) {
    val commands = LocalFiles.current
    var description by remember { mutableStateOf("") }
    var priority by remember { mutableStateOf("") }
    var due by remember { mutableStateOf("") }
    var calendar by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    fun add() {
        val source = page.text.orEmpty()
        val input = listOfNotNull(priority.takeIf { it.isNotEmpty() }?.let { "($it)" },
            LocalDate.now().toString(), description.trim(), due.takeIf { it.isNotEmpty() }?.let { "due:$it" })
        commands.updateList(page, source, addTask(source, input.joinToString(" ")))
        close()
    }
    ModalBottomSheet(close, sheetState = expandedSheet()) {
        Column(Modifier.imePadding().padding(horizontal = Tokens.fib13)) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ChoiceMenu(priority.ifEmpty { "Priority" }, priorities.associateWith { it.ifEmpty { "None" } }) { priority = it }
                AssistChip({ calendar = true }, { Text(due.ifEmpty { "Due date" }) })
                TagMenu("Project", rows.tags("+"), "+") { description = description.trimEnd() + " " + it }
                TagMenu("Context", rows.tags("@"), "@") { description = description.trimEnd() + " " + it }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                TextField(description, { description = it }, Modifier.weight(1f).focusRequester(focus),
                    placeholder = { Text("New task") }, singleLine = true,
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = {
                        if (description.isNotBlank() && !commands.busy) add()
                    }))
                FilledIconButton(::add, enabled = description.isNotBlank() && !commands.busy) { PixelIcon("check", "Add") }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        }
    }
    if (calendar) DateDialog(due, { calendar = false }) { due = it }
}

@Composable
private fun TagMenu(name: String, values: List<String>, prefix: String, insert: (String) -> Unit) {
    ChoiceMenu(name, values.associateWith { it } + (prefix to "New " + name.lowercase()), insert)
}

@Composable
private fun DateDialog(date: String, close: () -> Unit, select: (String) -> Unit) {
    val state = rememberDatePickerState(runCatching { LocalDate.parse(date).toEpochDay() * 86400000L }.getOrNull())
    DatePickerDialog(close, confirmButton = {
        TextButton({
            state.selectedDateMillis?.let { select(LocalDate.ofEpochDay(it / 86400000L).toString()) }
            close()
        }) { Text("Done") }
    }, dismissButton = { TextButton({ select(""); close() }) { Text("Clear") } }) { DatePicker(state) }
}

private fun revised(source: String, row: TaskRow, text: String, priority: String, due: String): String? {
    val changed = setTaskDescription(source, row.line, text) ?: return null
    val next = if (priority == row.priority) changed else setTaskPriority(changed, row.line, priority) ?: return null
    if (due == row.due) return next
    val raw = next.lines()[row.line.toInt()]
    val token = Regex("""(?<!\S)due:\d{4}-\d{2}-\d{2}(?!\S)""")
    val value = if (due.isEmpty()) "" else "due:$due"
    val updated = if (token.containsMatchIn(raw)) token.replaceFirst(raw, value) else "$raw $value"
    return editTask(next, row.line, updated)
}

@Composable
fun EditTask(page: Page, row: TaskRow, close: () -> Unit) {
    val commands = LocalFiles.current
    val source = remember { page.text.orEmpty() }
    var text by remember { mutableStateOf(taskDescription(source, row.line) ?: row.titleText) }
    var priority by remember { mutableStateOf(row.priority) }
    var due by remember { mutableStateOf(row.due) }
    var child by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf(false) }
    fun finish() {
        val next = revised(source, row, text.trim(), priority, due)
        val sub = child.orEmpty().trim()
        val change = if (sub.isEmpty() || next == null) next else addSubtask(next, row.line, LocalDate.now().toString(), sub)
        if (change == null || text.isBlank()) error = true
        else {
            if (source != change) commands.updateList(page, source, change)
            close()
        }
    }
    ModalBottomSheet(close, sheetState = expandedSheet()) {
        Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.fib13),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(close) { PixelIcon("close", "Cancel") }
                Text("Task", Modifier.weight(1f), style = Styles.uiSection)
                FilledIconButton(::finish) { PixelIcon("check", "Save task") }
            }
            TextField(text, { text = it }, Modifier.fillMaxWidth(), singleLine = true, isError = error)
            TaskDetails(priority, { priority = it }, due) { due = it }
            if (child == null) TextButton({ child = "" }) { Text("+  Add a subtask") }
            else TextField(child.orEmpty(), { child = it }, singleLine = true, label = { Text("Subtask") })
            TextButton({
                deleteTask(source, row.line)?.let { commands.updateList(page, source, it.source, it); close() }
            }) { Text(if (row.hasChildren) "Delete with subtasks" else "Delete", color = colors.danger) }
            if (row.date.isNotEmpty()) Text("Created " + shortDate(row.date), color = colors.textMuted, style = Styles.caption)
        }
    }
}

@Composable
private fun TaskDetails(priority: String, change: (String) -> Unit, due: String, update: (String) -> Unit) {
    var calendar by remember { mutableStateOf(false) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        priorities.forEach { p ->
            FilterChip(priority == p, { change(p) }, { Text(p.ifEmpty { "–" }, color = priorityColor(p)) })
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Due date", Modifier.weight(1f))
        if (due.isNotEmpty()) TextButton({ calendar = true }) { Text(due) }
        Switch(due.isNotEmpty(), { if (it) calendar = true else update("") })
    }
    if (calendar) DateDialog(due, { calendar = false }, update)
}

@Composable
fun expandedSheet() = rememberBottomSheetState(initialValue = SheetValue.Hidden,
    enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
