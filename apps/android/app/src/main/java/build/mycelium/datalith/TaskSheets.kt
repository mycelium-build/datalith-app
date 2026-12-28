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
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.window.PopupProperties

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

class NewTaskDraft {
    val field = mutableStateOf(TextFieldValue())
    val priority = mutableStateOf("")
    val due = mutableStateOf("")
    var saving by mutableStateOf(false)
}

@Composable
fun NewTask(page: Page, rows: List<TaskRow>, added: (ULong) -> Unit, close: () -> Unit) {
    val commands = LocalFiles.current
    val ui = commands.folder.ui
    val draft = ui.taskDrafts.getOrPut(page.entry.path) { NewTaskDraft() }
    var field by draft.field
    val description = field.text
    var priority by draft.priority
    var due by draft.due
    var calendar by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    fun insert(value: String) {
        val space = if (description.isEmpty() || description.endsWith(" ")) "" else " "
        val next = description + space + value
        field = TextFieldValue(next, TextRange(next.length))
        focus.requestFocus()
    }
    fun add(continueWriting: Boolean) {
        if (draft.saving || description.isBlank()) return
        val input = listOfNotNull(priority.takeIf { it.isNotEmpty() }?.let { "($it)" },
            LocalDate.now().toString(), description.trim(), due.takeIf { it.isNotEmpty() }?.let { "due:$it" })
        val source = page.text.orEmpty()
        val next = addTask(source, input.joinToString(" "))
        val previous = Triple(field, priority, due)
        draft.saving = true
        field = TextFieldValue()
        priority = ""
        due = ""
        ui.tasks.submit(page, source, next) { saved ->
            draft.saving = false
            if (saved) {
                added((next.count { it == '\n' } - 1).toULong())
                if (!continueWriting && field.text.isEmpty()) close()
            } else {
                val restored = listOf(previous.first.text, field.text).filter(String::isNotEmpty).joinToString(" ")
                field = TextFieldValue(restored, TextRange(restored.length))
                priority = previous.second
                due = previous.third
                commands.notifyUser("Couldn’t add the task. Your draft is still here.")
            }
        }
    }
    androidx.activity.compose.BackHandler(onBack = close)
    Box(Modifier.fillMaxSize().imePadding().navigationBarsPadding(), contentAlignment = Alignment.BottomCenter) {
        Box(Modifier.matchParentSize().clickable(remember { MutableInteractionSource() }, indication = null, onClick = close))
        Column(Modifier.fillMaxWidth().padding(bottom = Tokens.fib8)) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = Tokens.fib13, vertical = Tokens.fib8),
                horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
                Bubble(priority.ifEmpty { "Priority" }, priorities.associateWith { it.ifEmpty { "None" } }) { priority = it }
                BubbleButton(if (due.isEmpty()) "Due Date" else shortDate(due)) { calendar = true }
                TagMenu("Project", rows.tags("+"), "+", ::insert)
                TagMenu("Context", rows.tags("@"), "@", ::insert)
            }
            Row(Modifier.padding(horizontal = Tokens.fib13), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8),
                verticalAlignment = Alignment.CenterVertically) {
                IconButton(close) { PixelIcon("close", "Cancel") }
                TextField(field, { field = it }, Modifier.weight(1f).focusRequester(focus).shadow(Tokens.fib3, CircleShape),
                    placeholder = { Text("New Task") }, singleLine = true, shape = CircleShape, colors = findColors(),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = {
                        add(true)
                    }))
                FilledIconButton({ add(false) }, Modifier.size(Tokens.barAndroid), enabled = !draft.saving && description.isNotBlank()) {
                    PixelIcon("check", "Add Task")
                }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        }
    }
    if (calendar) DateDialog(due, { calendar = false }) { due = it }
}

@Composable
private fun BubbleButton(label: String, click: () -> Unit) {
    Surface(click, shape = CircleShape, color = if (colors.dark) colors.surfaceControl else colors.surfaceBar,
        contentColor = colors.text, shadowElevation = Tokens.fib3) {
        Box(Modifier.heightIn(min = Tokens.rowAndroid).padding(horizontal = Tokens.fib13), contentAlignment = Alignment.Center) {
            Text(label, style = styles.ui)
        }
    }
}

@Composable
private fun Bubble(label: String, options: Map<String, String>, pick: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        BubbleButton(label) { menu = true }
        DropdownMenu(menu, { menu = false }, properties = PopupProperties(focusable = false),
            shape = MaterialTheme.shapes.large) {
            options.forEach { (key, name) ->
                DropdownMenuItem({ Text(name) }, { menu = false; pick(key) })
            }
        }
    }
}

@Composable
private fun TagMenu(name: String, values: List<String>, prefix: String, insert: (String) -> Unit) {
    Bubble(name, values.associateWith { it } + (prefix to "New…")) { insert(if (it == prefix) it else "$it ") }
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
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        priorities.forEach { p ->
            FilterChip(priority == p, { change(p) }, { Text(p.ifEmpty { "–" }, color = priorityColor(p)) })
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Due Date", Modifier.weight(1f))
        if (due.isNotEmpty()) TextButton({ calendar = true }) { Text(due) }
        Switch(due.isNotEmpty(), { update(if (it) LocalDate.now().toString() else "") })
    }
    if (calendar) DateDialog(due, { calendar = false }, update)
}

@Composable
fun expandedSheet() = rememberBottomSheetState(initialValue = SheetValue.Hidden,
    enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
