@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.*
import androidx.compose.foundation.text.input.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.TaskRow
import build.mycelium.datalith.core.taskTagSlug
import java.time.LocalDate
import kotlin.math.roundToInt

internal enum class Option(val label: String, val prefix: String = "") {
    Priority("Priority"), Date("Due Date"), Project("Project", "+"), Context("Context", "@");

    fun value(fields: TaskFields) = when (this) {
        Priority -> fields.priority
        Date -> fields.due
        Project -> fields.project
        Context -> fields.context
    }

    fun label(fields: TaskFields): String {
        val value = value(fields)
        return when {
            value.isEmpty() -> label
            this == Date -> shortDate(value)
            else -> prefix + value
        }
    }

    fun update(fields: TaskFields, value: String) = when (this) {
        Priority -> fields.copy(priority = value)
        Date -> fields.copy(due = value)
        Project -> fields.copy(project = value)
        Context -> fields.copy(context = value)
    }
}

private fun TaskForm.choices(option: Option, rows: List<TaskRow>): Map<String, String> {
    val today = LocalDate.now()
    if (option == Option.Priority) return priorities.associateWith { it.ifEmpty { "None" } }
    if (option == Option.Date) return buildMap {
        put(today.toString(), "Today")
        put(today.plusDays(1).toString(), "Tomorrow")
        put(today.plusDays(7).toString(), "In 7 Days")
        if (fields.due.isNotEmpty()) put("", "None")
    }
    val typed = taskTagSlug(query)
    val tags = rows.tags(option.prefix).map { it.drop(1) }
    return buildMap {
        if (typed.isNotEmpty() && typed !in tags) put(typed, "Create " + option.prefix + typed)
        tags.filter { it.contains(typed, ignoreCase = true) }.forEach { put(it, option.prefix + it) }
        put("", "None")
    }
}

private fun TaskForm.choose(value: String) {
    val choice = option ?: return
    update(choice.update(fields, value))
    open(null)
}

private fun TaskEditor.confirm(enter: Boolean) {
    val current = form ?: return
    when {
        current.option != null -> {
            val name = taskTagSlug(current.query)
            if (name.isEmpty()) current.open(null) else current.choose(name)
        }
        !current.editing && current.fields.title.isBlank() -> if (current.child) hide()
        else -> keep(more = enter && !current.editing)
    }
}

@Composable
internal fun TaskComposer(editor: TaskEditor, form: TaskForm, rows: List<TaskRow>, modifier: Modifier, compact: Boolean) {
    val option = form.option
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val manager = LocalFocusManager.current
    BackHandler { if (option == null) editor.hide() else form.open(null) }
    LaunchedEffect(form, option) {
        if (option == Option.Date) {
            manager.clearFocus()
            keyboard?.hide()
        } else {
            focus.requestFocus()
            keyboard?.show()
        }
    }
    val padding = if (compact) 1.dp else Tokens.fib8
    Column(modifier.centeredWidth(640.dp)
        .verticalScroll(rememberScrollState()).padding(top = padding, bottom = if (option == Option.Date) 0.dp else padding)) {
        Surface(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib8), shape = RoundedCornerShape(28.dp),
            color = colors.surfaceControl, contentColor = colors.text, shadowElevation = Tokens.fib3) {
            FlowRow(Modifier.padding(horizontal = Tokens.fib8, vertical = padding),
                itemVerticalAlignment = Alignment.CenterVertically, verticalArrangement = Arrangement.spacedBy(5.dp)) {
                Row(if (compact) Modifier.weight(1f) else Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                    FilledTonalIconButton(form::discard, Modifier.offset(x = (-4).dp), enabled = !form.busy,
                        colors = IconButtonDefaults.filledTonalIconButtonColors(
                            containerColor = colors.text.copy(alpha = .06f), contentColor = colors.text)) {
                        PixelIcon("close", "Cancel")
                    }
                    TaskInput(form, focus, Modifier.weight(1f)) { editor.confirm(true) }
                    val label = when {
                        option != null -> "Done"
                        form.editing -> "Save Task"
                        form.child -> "Add Subtask"
                        else -> "Add Task"
                    }
                    ConfirmButton(label, !form.busy && (form.row != null || option != null || form.fields.title.isNotBlank())) {
                        editor.confirm(false)
                    }
                }
                TaskChips(option, form.fields, { form.open(it) }, compact, {
                    if (compact && form.editing) TaskActions(editor, form)
                }) {
                    if (option != null) Choices(option, form.choices(option, rows), option.value(form.fields), form::choose) {
                        form.open(null)
                    }
                }
                form.error?.let { Text(it, color = colors.danger.readableOn(colors.surfaceControl), style = styles.uiSecondary) }
                if (!compact && form.editing) {
                    HorizontalDivider(color = colors.hairline)
                    TaskActions(editor, form)
                }
            }
        }
        if (option == Option.Date) {
            Box(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerHigh).navigationBarsPadding()) {
                TaskCalendar(form.fields.due, form::choose)
            }
        }
    }
}

@Composable
private fun TaskActions(editor: TaskEditor, form: TaskForm) {
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        TextButton(editor::subtask, enabled = !form.busy, colors = ButtonDefaults.textButtonColors(contentColor = colors.textSelected)) {
            PixelIcon("plus", small = true)
            Spacer(Modifier.width(Tokens.fib8))
            Text("Add a Subtask")
        }
        TextButton({ form.delete() }, enabled = !form.busy, colors = ButtonDefaults.textButtonColors(contentColor = colors.text)) {
            PixelIcon("trash", tint = if (form.busy) LocalContentColor.current else colors.danger, small = true)
            Spacer(Modifier.width(Tokens.fib8))
            Text("Delete")
        }
    }
}

@Composable
private fun TaskInput(form: TaskForm, focus: FocusRequester, modifier: Modifier, enter: () -> Unit) {
    val option = form.option
    val label = when {
        option != null -> option.label
        form.child -> "Subtask of “" + form.row?.run { description.ifBlank { tags } } + "”"
        form.editing -> "Edit Task"
        else -> "New Task"
    }
    Column(modifier) {
        Text(label, style = styles.caption, color = if (form.editing) colors.textSelected else colors.textMuted)
        if (option == Option.Date) {
            Text(shortDate(form.fields.due).ifEmpty { "Choose a day" }, style = styles.ui)
        } else key(form, option) {
            val tag = option?.prefix?.isNotEmpty() == true
            val text = if (tag) form.query else form.fields.title
            val value = remember { TextFieldState(text, TextRange(text.length)) }
            LaunchedEffect(value) {
                snapshotFlow { value.text.toString() }.collect { input ->
                    if (tag) form.open(option, input) else form.update(form.fields.copy(title = input))
                }
            }
            LaunchedEffect(form.busy) {
                if (!form.busy && text.isEmpty() && value.text.isNotEmpty()) value.clearText()
            }
            TextField(value, shape = TextFieldDefaults.roundedShape,
                colors = TextFieldDefaults.tonalColors().copy(
                    focusedContainerColor = colors.surface, unfocusedContainerColor = colors.surface),
                prefix = if (tag) { { Text(option?.prefix.orEmpty(), style = styles.ui) } } else null,
                inputTransformation = InputTransformation {
                    if (form.busy) revertAllChanges()
                    else for (i in 0 until length) {
                        if (asCharSequence()[i] == '\n' || asCharSequence()[i] == '\r') replace(i, i + 1, " ")
                    }
                }, modifier = Modifier.fillMaxWidth().focusRequester(focus)
                    .semantics { contentDescription = label }
                    .onPreviewKeyEvent {
                        if (it.key != Key.Enter && it.key != Key.NumPadEnter) return@onPreviewKeyEvent false
                        if (it.type == KeyEventType.KeyDown && it.nativeKeyEvent.repeatCount == 0) enter()
                        true
                    },
                textStyle = styles.ui,
                lineLimits = if (tag) TextFieldLineLimits.SingleLine else TextFieldLineLimits.MultiLine(maxHeightInLines = 3),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), onKeyboardAction = { enter() })
        }
    }
}

private val stretch = CubicBezierEasing(.22f, 1.28f, .36f, 1f)

@Composable
private fun TaskChips(
    active: Option?, fields: TaskFields, open: (Option) -> Unit,
    compact: Boolean, actions: @Composable () -> Unit, choices: @Composable () -> Unit,
) {
    val progress by animateFloatAsState(if (active != null) 1f else 0f, tween(if (active != null) 420 else 380, easing = stretch))
    var last by remember { mutableStateOf(Option.Priority) }
    var origin by remember { mutableStateOf(0f to 0) }
    val fill = colors.text.copy(alpha = .06f)
    BoxWithConstraints(if (compact) Modifier.width(340.dp) else Modifier.fillMaxWidth()) {
        if (active == null) {
            val measurer = rememberTextMeasurer()
            val style = styles.uiSecondary.copy(fontSize = 14.sp)
            val labels = Option.entries.map { it.label(fields) }
            val total = labels.sumOf { measurer.measure(it, style).size.width }
            val space = with(LocalDensity.current) { (maxWidth - total.toDp() - 18.dp) / 8 }
            val paired = largeInterfaceText
            FlowRow(
                if (paired) Modifier.fillMaxWidth() else Modifier.horizontalScroll(rememberScrollState()),
                maxItemsInEachRow = if (paired) 2 else Int.MAX_VALUE,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Option.entries.forEachIndexed { index, option ->
                    var rect by remember { mutableStateOf(0f to 0) }
                    val selected = option.value(fields).isNotEmpty()
                    val priority = fields.priority.takeIf { selected && option == Option.Priority }
                    FilterChip(selected = selected, onClick = { last = option; origin = rect; open(option) },
                        label = {
                            val width = if (paired) Modifier.fillMaxWidth() else Modifier
                            Text(labels[index], width.clearAndSetSemantics {}, style = style, textAlign = TextAlign.Center, maxLines = 1)
                        },
                        shape = RoundedCornerShape(if (selected) 12.dp else 22.dp), border = null,
                        contentPadding = PaddingValues(horizontal = if (paired) 0.dp else (space - 8.dp).coerceAtLeast(0.dp)),
                        colors = taskChipColors(priority).copy(containerColor = fill),
                        modifier = (if (paired) Modifier.weight(1f) else Modifier).heightIn(min = 44.dp).onGloballyPositioned {
                            rect = it.positionInRoot().x to it.size.width
                        }.semantics { contentDescription = if (selected) option.label + " " + labels[index] else option.label }
                            .reveal(index, 300, 70, 30))
                }
                actions()
            }
        }
        var left by remember { mutableFloatStateOf(0f) }
        if (active != null || progress > .01f) {
            Surface(Modifier.fillMaxWidth().onGloballyPositioned { left = it.positionInRoot().x }
                .layout { measurable, constraints ->
                    val width = (origin.second + (constraints.maxWidth - origin.second) * progress).roundToInt().coerceAtLeast(1)
                    val content = measurable.measure(constraints.copy(minWidth = width, maxWidth = width))
                    layout(constraints.maxWidth, content.height) {
                        content.place(((origin.first - left) * (1f - progress)).roundToInt(), 0)
                    }
                }.heightIn(min = Tokens.rowAndroid), shape = RoundedCornerShape(24.dp),
                color = fill, contentColor = colors.text) {
                if (active == null) Box(Modifier.fillMaxWidth().height(Tokens.rowAndroid), contentAlignment = Alignment.Center) {
                    Text(last.label(fields), style = styles.ui, maxLines = 1)
                } else choices()
            }
        }
    }
}

@Composable
private fun Modifier.reveal(index: Int, duration: Int, delay: Int, step: Int): Modifier {
    val scale = remember { Animatable(0f) }
    LaunchedEffect(Unit) { scale.animateTo(1f, tween(duration, delay + index * step, stretch)) }
    return graphicsLayer {
        alpha = scale.value.coerceIn(0f, 1f)
        scaleX = .8f + .2f * scale.value
        scaleY = scaleX
    }
}

@Composable
private fun Choices(option: Option, options: Map<String, String>, selected: String, pick: (String) -> Unit, cancel: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(cancel) { PixelIcon("chevron-left", "Back to task") }
        if (option == Option.Priority || option == Option.Date) {
            Box(Modifier.weight(1f).selectableGroup()) {
                ConnectedChoices(option.label, options.keys.toList(), selected, ink = {
                    if (option == Option.Priority) priorityColor(it).readableOn(colors.surfaceControl) else colors.text
                }, label = options::getValue, choose = pick)
            }
        } else Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            val chipColors = taskChipColors()
            options.entries.forEachIndexed { i, (key, label) ->
                TextButton({ pick(key) }, Modifier.reveal(i.coerceAtMost(7), 260, 50, 22)
                    .semantics { this.selected = key == selected }
                    .defaultMinSize(minWidth = 44.dp), contentPadding = PaddingValues(horizontal = 6.dp),
                    shape = FilterChipDefaults.shape, colors = ButtonDefaults.textButtonColors(
                        containerColor = if (key == selected) chipColors.selectedContainerColor else androidx.compose.ui.graphics.Color.Transparent,
                        contentColor = if (key == selected) chipColors.selectedLabelColor else chipColors.labelColor)) {
                    Text(label, style = styles.uiSecondary.copy(fontSize = 14.sp), maxLines = 1)
                }
            }
        }
    }
}
