package build.mycelium.datalith.native.ui.todo

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.defaultTodoQuery
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.note.DocumentCaption
import build.mycelium.datalith.native.ui.note.Title
import build.mycelium.datalith.native.workspace.*
import uniffi.datalith_android_ffi.*

internal val TodoQuery.filtered
    get() = status != TodoStatus.ALL || priority != null || tags.isNotEmpty()
internal val TodoQuery.sorted
    get() = sort != TodoSort.DATE || reverse

internal fun String.displayName() = lowercase().replaceFirstChar { it.uppercase() }

@Composable
fun Todo(s: WorkspaceState, vm: Workspace, list: LazyListState, editing: (Boolean) -> Unit) {
    val doc = s.document ?: return
    val page = doc.todo ?: return
    val host = LocalView.current
    val q = s.todoQuery
    var add by rememberSaveable(doc.path) { mutableStateOf("") }
    val filename = doc.path.substringAfterLast('/')
    DisposableEffect(Unit) { onDispose { editing(false) } }
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).widthIn(max = 680.dp).fillMaxWidth(),
        ) {
            item("header") {
                DocumentCaption(doc.path, s.readOnly)
                Title(filename.substringBeforeLast('.'))
                TodoField(
                    q.search,
                    "Search tasks…",
                    { vm.todoQuery(q.copy(search = it)) },
                    onFocus = editing,
                    search = true,
                )
                if (q.filtered) {
                    FlowRow(
                        Modifier.padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        if (q.status != TodoStatus.ALL)
                            Chip(q.status.name.displayName() + " ×") {
                                vm.todoQuery(q.copy(status = TodoStatus.ALL))
                            }
                        q.priority?.let {
                            Chip("Priority $it ×") { vm.todoQuery(q.copy(priority = null)) }
                        }
                        for (tag in q.tags) Chip("$tag ×") {
                            vm.todoQuery(q.copy(tags = q.tags - tag))
                        }
                    }
                }
                val progress =
                    if (page.tasks.isEmpty()) 0f else page.completed.toFloat() / page.tasks.size
                Box(
                    Modifier.fillMaxWidth().height(2.dp).background(colors.hairline).semantics {
                        progressBarRangeInfo = ProgressBarRangeInfo(progress, 0f..1f)
                        contentDescription =
                            "${page.completed} of ${page.tasks.size} tasks completed"
                    }
                ) {
                    Spacer(
                        Modifier.fillMaxWidth(progress).fillMaxHeight().background(colors.success)
                    )
                }
            }
            if (page.visible.isEmpty())
                item("empty") {
                    Column(
                        Modifier.fillMaxWidth().padding(16.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            if (page.tasks.isEmpty()) "No tasks yet" else "No tasks match",
                            fontFamily = pixel,
                            color = colors.muted,
                            fontSize = 16.sp,
                        )
                        if (page.tasks.isNotEmpty())
                            TextButton(
                                onClick = {
                                    vm.todoQuery(
                                        defaultTodoQuery().copy(sort = q.sort, reverse = q.reverse)
                                    )
                                }
                            ) {
                                Text("Clear filters")
                            }
                    }
                }
            items(page.visible, key = { it }) { id ->
                val task = page.tasks[id]
                TaskRow(
                    task,
                    s.readOnly,
                    id in q.collapsed,
                    toggle = {
                        vm.editTask(
                            doc,
                            id,
                            TodoEdit.Toggle,
                            onToggled = { checked ->
                                val accessibility =
                                    host.context.getSystemService(
                                        android.view.accessibility.AccessibilityManager::class.java
                                    )
                                if (accessibility.isTouchExplorationEnabled) {
                                    host.announceForAccessibility(
                                        if (checked) "Checked" else "Not checked"
                                    )
                                }
                            },
                        )
                    },
                    open = { vm.openTask(doc, task) },
                    collapse = {
                        vm.todoQuery(
                            q.copy(
                                collapsed =
                                    if (id in q.collapsed) q.collapsed - id else q.collapsed + id
                            )
                        )
                    },
                    tag = { if (it !in q.tags) vm.todoQuery(q.copy(tags = q.tags + it)) },
                )
                HorizontalDivider(thickness = .5.dp, color = colors.hairline)
            }
        }
        if (!s.readOnly) {
            HorizontalDivider(thickness = .5.dp, color = colors.hairline)
            Box(Modifier.widthIn(max = 680.dp).fillMaxWidth()) {
                TodoField(
                    add,
                    "Add a task…",
                    { add = it },
                    editing,
                    submit = {
                        val text = add
                        if (text.isNotBlank()) {
                            add = ""
                            vm.editTask(
                                doc,
                                null,
                                TodoEdit.Add(text),
                                onError = { error ->
                                    if (add.isEmpty()) add = text
                                    vm.showError(error, "Couldn’t add the task")
                                },
                            )
                        }
                    },
                )
            }
        }
    }
}

@Composable
private fun TodoField(
    value: String,
    hint: String,
    change: (String) -> Unit,
    onFocus: (Boolean) -> Unit,
    search: Boolean = false,
    submit: (() -> Unit)? = null,
) {
    BasicTextField(
        value,
        change,
        modifier =
            Modifier.fillMaxWidth()
                .onFocusChanged { onFocus(it.isFocused) }
                .semantics { contentDescription = hint }
                .onPreviewKeyEvent {
                    if (submit != null && (it.key == Key.Enter || it.key == Key.NumPadEnter)) {
                        if (it.type == KeyEventType.KeyUp) submit()
                        true
                    } else false
                },
        singleLine = true,
        cursorBrush = SolidColor(colors.accent),
        textStyle =
            TextStyle(
                color = colors.fg,
                fontSize = 16.sp,
                fontFamily = if (search) fonts.chrome else fonts.reading,
            ),
        keyboardOptions =
            KeyboardOptions(imeAction = if (search) ImeAction.Search else ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { submit?.invoke() }),
        decorationBox = { field ->
            Row(
                Modifier.heightIn(min = if (search) 44.dp else 48.dp).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (search) Glyph(R.drawable.search)
                Box(Modifier.weight(1f).padding(vertical = 8.dp)) {
                    if (value.isEmpty()) Text(hint, fontSize = 16.sp, color = colors.muted)
                    field()
                }
                if (search && value.isNotEmpty())
                    Tool(R.drawable.close, "Clear search", followsText = true) { change("") }
            }
        },
    )
}

internal fun priorityTint(priority: String) =
    when (priority) {
        "A" -> Color(0xffef4444)
        "B" -> Color(0xfff97316)
        "C" -> Color(0xffeab308)
        "D" -> Color(0xff22c55e)
        "E" -> Color(0xff3b82f6)
        else -> Color(0xff9ca3af)
    }

@Composable
internal fun Pill(text: String, tint: Color, priority: Boolean = false) {
    Text(
        text,
        Modifier.background(
                tint.copy(alpha = if (priority) .18f else .10f),
                RoundedCornerShape(8.dp),
            )
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = tint,
        fontSize = 13.sp,
        lineHeight = 18.sp,
        fontWeight = if (priority) FontWeight.SemiBold else FontWeight.Normal,
    )
}

@Composable
internal fun Chip(text: String, click: () -> Unit) {
    Box(
        Modifier.clickable(onClick = click).sizeIn(minWidth = 48.dp, minHeight = 48.dp),
        contentAlignment = Alignment.Center,
    ) {
        Pill(text, colors.muted)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun TaskRow(
    task: TodoTask,
    readOnly: Boolean,
    collapsed: Boolean,
    toggle: () -> Unit,
    open: () -> Unit,
    collapse: () -> Unit,
    tag: (String) -> Unit,
) {
    val large = LocalDensity.current.fontScale >= 1.5f
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val indent = minOf((24 * task.depth).dp, maxWidth / 3)
        Row(
            Modifier.fillMaxWidth()
                .padding(start = 4.dp + indent, end = 12.dp)
                .heightIn(min = 48.dp)
        ) {
            TaskCheckbox(task.done, !readOnly, task.description, toggle)
            Column(
                taskLabelAlignment()
                    .weight(1f)
                    .combinedClickable(onClick = open, onLongClick = open)
                    .padding(vertical = 8.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.Top,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (!large)
                        task.priority?.let {
                            Box(Modifier.alignByBaseline()) {
                                Pill("($it)", priorityTint(it), true)
                            }
                        }
                    val label = buildAnnotatedString {
                        if (!large && task.creationDate != null) {
                            withStyle(SpanStyle(color = colors.muted, fontSize = 13.sp)) {
                                append(task.creationDate)
                                append("  ")
                            }
                        }
                        withStyle(
                            SpanStyle(
                                textDecoration = if (task.done) TextDecoration.LineThrough else null
                            )
                        ) {
                            append(task.description)
                        }
                    }
                    Text(
                        label,
                        Modifier.alignByBaseline(),
                        fontFamily = fonts.reading,
                        fontSize = 16.sp,
                        lineHeight = 24.sp,
                        color = if (task.done) colors.muted else colors.fg,
                    )
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (large) {
                        task.priority?.let { Pill("($it)", priorityTint(it), true) }
                        task.creationDate?.let { Text(it, color = colors.muted, fontSize = 13.sp) }
                    }
                    for (token in task.projects + task.contexts) Chip(token) { tag(token) }
                }
            }
            if (task.children.isNotEmpty())
                Box(Modifier.alignBy { it.measuredHeight / 2 }) {
                    Tool(
                        if (collapsed) R.drawable.chevron_right else R.drawable.chevron_down,
                        if (collapsed) "Expand subtasks" else "Collapse subtasks",
                        followsText = true,
                        click = collapse,
                    )
                }
        }
    }
}
