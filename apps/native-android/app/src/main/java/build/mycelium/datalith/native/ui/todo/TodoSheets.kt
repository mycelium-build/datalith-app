package build.mycelium.datalith.native.ui.todo

import android.app.DatePickerDialog
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.shell.systemBarIcons
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.*
import java.time.LocalDate
import uniffi.datalith_android_ffi.*

@Composable
internal fun TodoSheetContent(s: WorkspaceState, vm: Workspace) {
    val doc = s.document ?: return
    val page = doc.todo ?: return
    val q = s.todoQuery
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        when (s.sheet) {
            Sheet.TodoFilter -> {
                GroupLabel("Status")
                for (status in TodoStatus.entries) Choice(
                    status.name.displayName(),
                    q.status == status,
                ) {
                    vm.todoQuery(q.copy(status = status))
                    vm.sheet(null)
                }
                GroupLabel("Priority")
                for (priority in listOf("A", "B", "C")) Choice(
                    "Priority $priority",
                    q.priority == priority,
                ) {
                    vm.todoQuery(q.copy(priority = priority.takeUnless { it == q.priority }))
                    vm.sheet(null)
                }
                for ((prefix, name) in listOf('+' to "Projects", '@' to "Contexts")) {
                    val tags = page.tags.filter { it.token.startsWith(prefix) }
                    if (tags.isNotEmpty()) GroupLabel(name)
                    for (tag in tags) Choice(
                        tag.token,
                        tag.token in q.tags,
                        tag.count,
                        multi = true,
                    ) {
                        val selected =
                            if (tag.token in q.tags) q.tags - tag.token else q.tags + tag.token
                        vm.todoQuery(q.copy(tags = selected))
                    }
                }
            }
            Sheet.TodoSortOrder -> {
                GroupLabel("Sort")
                for (sort in TodoSort.entries) Choice(sort.name.displayName(), q.sort == sort) {
                    vm.todoQuery(q.copy(sort = sort))
                }
                HorizontalDivider(color = colors.hairline)
                Choice("Reverse order", q.reverse, multi = true) {
                    vm.todoQuery(q.copy(reverse = !q.reverse))
                }
            }
            Sheet.TodoTask -> {
                val editor = s.taskEditor ?: return
                val task = page.tasks.getOrNull(editor.id) ?: return
                key(task.id) {
                    TaskDetails(task, s.readOnly, editor, vm) { edit ->
                        vm.editTask(doc, task.id, edit)
                    }
                }
            }
            else -> Unit
        }
    }
}

@Composable
private fun GroupLabel(label: String) {
    Text(
        label,
        Modifier.padding(vertical = 8.dp),
        color = colors.muted,
        fontWeight = FontWeight.SemiBold,
        fontSize = 14.sp,
    )
}

@Composable
private fun Choice(
    label: String,
    checked: Boolean,
    count: Int? = null,
    multi: Boolean = false,
    click: () -> Unit,
) {
    val select =
        if (multi) Modifier.toggleable(checked, role = Role.Checkbox) { click() }
        else Modifier.selectable(checked, role = Role.RadioButton, onClick = click)
    Row(
        Modifier.fillMaxWidth().then(select).heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(label, Modifier.weight(1f), color = colors.fg, fontSize = 16.sp)
        count?.let { Text(it.toString(), color = colors.muted, fontSize = 14.sp) }
        if (checked) Glyph(R.drawable.check, tint = colors.accent)
    }
}

@Composable
private fun TaskDetails(
    task: TodoTask,
    readOnly: Boolean,
    editor: TaskEditor,
    vm: Workspace,
    edit: (TodoEdit) -> Unit,
) {
    if (readOnly) {
        Text(
            task.description,
            fontFamily = fonts.reading,
            color = colors.fg,
            fontSize = 16.sp,
            lineHeight = 24.sp,
        )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            task.priority?.let { Pill("($it)", priorityTint(it), true) }
            task.creationDate?.let { Text(it, color = colors.muted, fontSize = 13.sp) }
            for (tag in task.projects + task.contexts) Pill(tag, colors.muted)
        }
        return
    }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    OutlinedTextField(
        editor.field,
        vm::taskText,
        Modifier.fillMaxWidth().focusRequester(focus),
        label = { Text("Task") },
        textStyle = LocalTextStyle.current.copy(fontFamily = fonts.reading),
        minLines = 2,
    )
    LaunchedEffect(task.id) {
        if (editor.focusOnOpen) {
            focus.requestFocus()
            keyboard?.show()
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { GroupLabel("Priority") }
        Tool(R.drawable.arrow_up, "Raise priority", followsText = true) { edit(TodoEdit.PriorityUp) }
        Tool(R.drawable.arrow_down, "Lower priority", followsText = true) { edit(TodoEdit.PriorityDown) }
    }
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        val choices = listOf(null, "A", "B", "C", "D", "E")
        for (priority in choices) {
            val selected = priority == task.priority
            val shape = RoundedCornerShape(8.dp)
            Box(
                Modifier.selectable(selected, role = Role.RadioButton) {
                        edit(TodoEdit.SetPriority(priority))
                    }
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .border(1.dp, if (selected) colors.accent else Color.Transparent, shape),
                contentAlignment = Alignment.Center,
            ) {
                if (priority != null) Pill("($priority)", priorityTint(priority), true)
                else Text("None", color = colors.muted, fontSize = 14.sp)
            }
        }
        if (task.priority != null && task.priority !in choices)
            Pill("(${task.priority})", priorityTint(task.priority!!), true)
    }
    GroupLabel("Creation date")
    var picking by rememberSaveable { mutableStateOf(false) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TextButton(onClick = { picking = true }) { Text(task.creationDate ?: "Set date") }
        if (task.creationDate != null)
            TextButton(onClick = { edit(TodoEdit.SetDate(null)) }) { Text("Clear date") }
    }
    if (picking) {
        val context = LocalContext.current
        val light = colors.bg.luminance() > .179f
        DisposableEffect(Unit) {
            val date = task.creationDate?.let(LocalDate::parse) ?: LocalDate.now()
            val dialog =
                DatePickerDialog(
                    context,
                    if (light) android.R.style.Theme_Material_Light_Dialog_Alert
                    else android.R.style.Theme_Material_Dialog_Alert,
                    { _, year, month, day ->
                        edit(TodoEdit.SetDate(LocalDate.of(year, month + 1, day).toString()))
                        picking = false
                    },
                    date.year,
                    date.monthValue - 1,
                    date.dayOfMonth,
                )
            dialog.setOnDismissListener { picking = false }
            dialog.show()
            dialog.window?.systemBarIcons(light, light)
            onDispose { dialog.dismiss() }
        }
    }
    HorizontalDivider(color = colors.hairline)
    TextButton(onClick = { edit(TodoEdit.AddSubtask) }) { Text("Add subtask") }
    if (editor.field.text != task.description) {
        FlowRow {
            TextButton(onClick = vm::closeTask, enabled = editor.field.text.isNotBlank()) {
                Text("Save")
            }
            TextButton(onClick = { vm.discardTask() }) { Text("Cancel") }
        }
    }
    TextButton(onClick = { edit(TodoEdit.Delete) }) {
        Text("Delete", color = MaterialTheme.colorScheme.error)
    }
}
