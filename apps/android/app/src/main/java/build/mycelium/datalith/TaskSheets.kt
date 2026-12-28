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
fun TaskCalendar(date: String, select: (String) -> Unit) {
    val initial = remember { runCatching { LocalDate.parse(date).toEpochDay() * 86400000L }.getOrNull() }
    val state = rememberDatePickerState(initial)
    val choose by rememberUpdatedState(select)
    val picker = remember(state) {
        object : DatePickerState by state {
            override var selectedDateMillis: Long?
                get() = state.selectedDateMillis
                set(day) {
                    state.selectedDateMillis = day
                    if (day != null) choose(LocalDate.ofEpochDay(day / 86400000L).toString())
                }
        }
    }
    DatePicker(picker, title = null, headline = null, showModeToggle = false)
}

internal data class TaskFields(val title: String, val priority: String, val due: String, val child: String = "")

internal class TaskForm(val page: Page, val row: TaskRow, val writes: TaskWrites, val close: () -> Unit) {
    private var source = page.text.orEmpty()
    private var line = row.line
    private var saved = TaskFields(taskDescription(source, row.line) ?: row.description, row.priority, row.due)
    var fields by mutableStateOf(saved)
    var error by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
    private var closing = false
    private var pending = false
    private var closed = false

    private fun revised(next: TaskFields): String? {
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

    private fun rebase(deleting: Boolean): Boolean {
        val current = page.text ?: return false
        if (current == source) return true
        val before = source.lines()
        val after = current.lines()
        val raw = before.getOrNull(line.toInt()) ?: return false
        if (before.count { it == raw } != 1) return false
        val index = after.indices.singleOrNull { after[it] == raw } ?: return false
        if (saved.child.isNotEmpty() && before.getOrNull(line.toInt() + 1) != after.getOrNull(index + 1)) return false
        if (deleting) {
            val old = deleteTask(source, line) ?: return false
            val new = deleteTask(current, index.toULong()) ?: return false
            if (old.removed.map { before[it.toInt()] } != new.removed.map { after[it.toInt()] }) return false
        }
        line = index.toULong()
        source = current
        return true
    }

    fun save(finish: Boolean = false, retry: Boolean = true) {
        if (closed) return
        closing = closing || finish
        if (busy) {
            pending = true
            return
        }
        val input = fields
        val next = input.copy(title = input.title.trim(), child = input.child.trim())
        if (next == saved) {
            if (closing) discard()
            return
        }
        if (!rebase(false)) return changed()
        if (next.title.isEmpty() || (saved.child.isNotEmpty() && next.child.isEmpty())) {
            fail("Enter a task description.")
            return
        }
        val result = revised(next) ?: return fail()
        submit(input, next, result, retry)
    }

    private fun submit(input: TaskFields, next: TaskFields, result: String, retry: Boolean) {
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
            } else if (retry && page.text != source) save(retry = false)
            else fail()
        }
    }

    private fun fail(reason: String = "Couldn’t save. Your changes are still here.") {
        closing = false
        pending = false
        error = reason
    }

    private fun changed() = fail("This task changed elsewhere. Keep editing or discard your changes.")

    fun discard() {
        closed = true
        close()
    }

    fun delete(retry: Boolean = true) {
        if (busy || closed) return
        if (!rebase(true)) return changed()
        busy = true
        writes.delete(page, source, row.copy(line = line)) { saved ->
            busy = false
            if (saved) discard()
            else if (retry && page.text != source) delete(false)
            else fail()
        }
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
            RejectFeedback(form.error)
            form.error?.let {
                Text(it, color = colors.danger)
                TextButton(form::discard, enabled = !form.busy) { Text("Discard Changes") }
            }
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
            TextButton({ form.delete() }, enabled = !form.busy) {
                Text("Delete", color = colors.danger)
            }
            if (row.date.isNotEmpty()) Text("Created " + shortDate(row.date), color = colors.textMuted, style = styles.caption)
        }
    }
}

@Composable
private fun TaskDetails(priority: String, change: (String) -> Unit, due: String, update: (String) -> Unit) {
    var calendar by remember { mutableStateOf(false) }
    val manager = androidx.compose.ui.platform.LocalFocusManager.current
    val tick = selectionTick()
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        priorities.forEach { p ->
            FilterChip(priority == p, { if (p != priority) tick(); change(p) },
                label = { Text(p.ifEmpty { "–" }) }, colors = taskChipColors(p))
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Due Date", Modifier.weight(1f))
        if (due.isNotEmpty()) TextButton({ manager.clearFocus(); calendar = !calendar }) { Text(due) }
        Switch(due.isNotEmpty(), { calendar = false; update(if (it) LocalDate.now().toString() else "") })
    }
    if (calendar) TaskCalendar(due) {
        calendar = false
        update(it)
    }
}

@Composable
fun expandedSheet() = rememberBottomSheetState(initialValue = SheetValue.Hidden,
    enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
