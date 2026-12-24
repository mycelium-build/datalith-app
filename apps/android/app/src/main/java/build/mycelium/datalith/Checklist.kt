package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.input.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import build.mycelium.datalith.core.*
import java.time.LocalDate

fun LazyListScope.checklist(vault: Vault, source: String, options: TaskOptions, list: TaskList, highlighted: Int?) {
    item {
        Column(Modifier.padding(horizontal = Tokens.space4, vertical = Tokens.space2)
            .semantics { liveRegion = LiveRegionMode.Polite }) {
            Text(list.progress, style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
            if (options.active) Text(text(TextKey.FILTERED) + options.label, color = rgba(colors().textLink))
            if (options.search) {
                val focus = remember { FocusRequester() }
                LaunchedEffect(Unit) { focus.requestFocus() }
                OutlinedTextField(options.query, { options.query = it }, Modifier.fillMaxWidth().focusRequester(focus)
                    .named(TextKey.SEARCH_LIST), shape = RectangleShape, singleLine = true,
                    trailingIcon = { Tool(TextKey.CLOSE, "close") { options.search = false; options.query = "" } },
                    placeholder = { Text(text(TextKey.SEARCH_LIST)) })
            }
            if (list.parseErrors.isNotEmpty()) {
                Text(text(TextKey.UNREADABLE_LINES), style = LocalFonts.current.body(bold = true))
                val raw = remember(source) { source.split('\n') }
                list.parseErrors.forEach { line ->
                    Text((line + 1u).toString() + "  " + raw[line.toInt()].trimEnd('\r'), style = LocalFonts.current.body(14, TextKey.CODE))
                }
            }
            if (list.rows.isEmpty()) Text(text(TextKey.NO_TASKS))
        }
    }
    itemsIndexed(list.rows, key = { _, row -> row.line.toLong() }) { index, row ->
        Column(Modifier.animateItem().passage(highlighted == index + 2)) {
            TaskItem(row, vault, source, options)
            HorizontalDivider(color = rgba(colors().hairline))
        }
    }
}

@Composable
private fun TaskItem(row: TaskRow, vault: Vault, source: String, options: TaskOptions) {
    val fonts = LocalFonts.current
    val palette = colors()
    val feedback = LocalHapticFeedback.current
    val ink = when (row.priority) {
        "A" -> palette.prioAInk
        "B" -> palette.prioBInk
        "C" -> palette.prioCInk
        "D" -> palette.prioDInk
        else -> palette.prioEInk
    }
    var menu by remember(source, row.line) { mutableStateOf<TextKey?>(null) }
    Row(Modifier.fillMaxWidth().padding(start = Tokens.space4 * row.depth.coerceAtMost(5uL).toInt(), end = Tokens.space2)) {
        if (row.hasChildren && !options.active) {
            val closed = row.line in options.collapsed
            Tool(if (closed) TextKey.EXPAND else TextKey.COLLAPSE, if (closed) "chevron-right" else "chevron-down") {
                if (closed) options.collapsed.remove(row.line) else options.collapsed.add(row.line)
            }
        }
        Box(Modifier.size(Tokens.rowAndroid).semantics { contentDescription = row.description }
            .toggleable(row.done, enabled = vault.canEdit, role = Role.Checkbox) { checked ->
                vault.transform(source, { toggleTask(it, row.line, LocalDate.now().toString()) }) {
                    feedback.performHapticFeedback(if (checked) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
                }
            }, contentAlignment = Alignment.Center) {
            val control = Modifier.size(Tokens.iconMd + Tokens.borderWidth)
            val alpha = if (!vault.canEdit) Tokens.opacityDisabled else 1f
            if (row.done) {
                Box(control.background(rgba(palette.accent).copy(alpha = alpha)), contentAlignment = Alignment.Center) {
                    Pixel("check", Tokens.iconSm, rgba(palette.textOnAccent))
                }
            } else Box(control.border(Tokens.borderWidth, rgba(palette.textMuted).copy(alpha = alpha)))
        }
        Text(if (row.priority.isEmpty()) "" else "(${row.priority})",
            Modifier.widthIn(min = Tokens.space8).padding(top = Tokens.space3, end = Tokens.space2),
            style = fonts.body(14, bold = true), color = rgba(ink))
        Box(Modifier.weight(1f)) {
            Column(Modifier.fillMaxWidth().combinedClickable(
                enabled = vault.canEdit && !vault.busy && !vault.composing,
                onClickLabel = text(TextKey.EDIT_TASK),
                onLongClick = { menu = TextKey.EDIT_TASK },
                onClick = { if (vault.source == source) vault.beginTask(row.line) })
                .heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.space3)) {
                Text(row.description, style = fonts.body(),
                    color = rgba(palette.text).copy(alpha = if (row.done) Tokens.opacityDone else 1f),
                    textDecoration = if (row.done) TextDecoration.LineThrough else null)
                if (row.tags.isNotEmpty()) Text(row.tags, color = rgba(palette.textMuted), style = fonts.body(14))
                if (row.date.isNotEmpty()) Text(row.date, color = rgba(palette.textMuted), style = fonts.body(14))
            }
            if (menu != null) TaskActions(vault, source, row, options, menu) { menu = it }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TaskSheet(vault: Vault, draft: Draft, options: TaskOptions) {
    val child = draft.input == Input.SUBTASK
    val line = requireNotNull(draft.line)
    val value = if (child) draft.value else vault.taskText
    val cancel by rememberUpdatedState(if (child) confirmDiscard({ value.isNotEmpty() }, vault::endInput)
        else vault::finishEditing)
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded), confirmValueChange = { target ->
        if (target == SheetValue.Hidden && vault.busy) false
        else if (target == SheetValue.Hidden && (!child || vault.draft?.value?.isNotEmpty() == true)) {
            cancel()
            false
        } else true
    })
    val ready = !vault.busy && vault.canEdit && !vault.conflict
    val valid = ready && value.isNotBlank() && '\n' !in value && '\r' !in value
    ModalBottomSheet(onDismissRequest = { if (!vault.busy) cancel() }, sheetState = sheet,
        containerColor = rgba(colors().surface), contentColor = rgba(colors().text)) {
        Column(Modifier.imePadding().verticalScroll(rememberScrollState()).padding(Tokens.space4)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Tool(TextKey.CLOSE, "close", !vault.busy, cancel)
                Text(text(if (child) TextKey.ADD_SUBTASK else TextKey.EDIT_TASK), Modifier.weight(1f), style = LocalFonts.current.body(18, bold = true))
                if (child) TextButton({ vault.submitTask { options.collapsed.clear(); options.reset() } }, enabled = valid) {
                    Text(text(TextKey.SAVE))
                }
            }
            val focus = remember { FocusRequester() }
            if (child) LaunchedEffect(Unit) { focus.requestFocus() }
            OutlinedTextField(value, { if (ready) vault.changeInput(it) },
                Modifier.fillMaxWidth().focusRequester(focus).named(TextKey.DESCRIPTION),
                textStyle = LocalFonts.current.body(), readOnly = !ready, maxLines = 5, shape = RectangleShape,
                keyboardOptions = KeyboardOptions(imeAction = if (child) ImeAction.Done else ImeAction.Default))
            if (!child) {
                val template = vault.taskTemplate
                val row = remember(template) {
                    tasks(template, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows.firstOrNull { it.line == line }
                }
                var menu by remember { mutableStateOf<TextKey?>(null) }
                Box {
                    Column {
                        for (key in listOf(TextKey.PRIORITY, TextKey.CREATED, TextKey.ADD_SUBTASK, TextKey.DELETE)) {
                            val enabled = if (key == TextKey.ADD_SUBTASK) valid else ready
                            TextButton({
                                val latest = vault.draft?.value ?: return@TextButton
                                when (key) {
                                    TextKey.ADD_SUBTASK -> vault.beginSubtask(latest, line)
                                    TextKey.DELETE -> removeTask(vault, latest, line, options, vault.taskTemplate)
                                    else -> menu = key
                                }
                            }, Modifier.fillMaxWidth(), enabled = enabled,
                                colors = if (key == TextKey.DELETE) ButtonDefaults.textButtonColors(contentColor = rgba(colors().danger)) else neutralButtonColors()) {
                                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween,
                                    itemVerticalAlignment = Alignment.CenterVertically) {
                                    Text(text(key), Modifier.padding(end = Tokens.space2), style = LocalFonts.current.body())
                                    Row(verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                                        when (key) {
                                            TextKey.PRIORITY -> {
                                                Text(row?.priority.orEmpty().ifEmpty { text(TextKey.NO_PRIORITY) }, style = LocalFonts.current.body(16))
                                                Pixel("chevron-down", Tokens.iconSm)
                                            }
                                            TextKey.CREATED -> { Text(row?.date.orEmpty(), style = LocalFonts.current.body(16)); Pixel("calendar", Tokens.iconSm) }
                                            TextKey.ADD_SUBTASK -> Pixel("plus", Tokens.iconSm)
                                            else -> Pixel("trash", Tokens.iconSm)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    TaskFields(menu, row?.priority.orEmpty(), row?.date.orEmpty(), line, { menu = null }) { edit ->
                        vault.changeTask(edit(vault.taskTemplate), vault.taskText)
                    }
                }
            }
        }
    }
}

@Composable
fun TaskInput(vault: Vault, modifier: Modifier, added: () -> Unit) {
    val active = requireNotNull(vault.draft)
    val field = remember { TextFieldState(active.value) }
    val cancel = confirmDiscard({ field.text.isNotEmpty() || active.queued.isNotEmpty() }, vault::endInput)
    BackHandler(enabled = !vault.busy, onBack = cancel)
    val focus = remember { FocusRequester() }
    val retry = !vault.busy && active.queued.isNotEmpty()
    fun add() {
        if (field.text.isBlank() && !retry) return
        vault.submitTask(added)
        if (vault.draft?.value == "") field.clearText()
    }
    Row(modifier.fillMaxWidth().background(rgba(colors().surface)).padding(vertical = Tokens.space2),
        verticalAlignment = Alignment.CenterVertically) {
        Tool(TextKey.CLOSE, "close", !vault.busy, cancel)
        OutlinedTextField(field, Modifier.weight(1f).focusRequester(focus), readOnly = !vault.canEdit,
            inputTransformation = InputTransformation {
                // Consume Return in the IME edit. A separate clear restarts the connection.
                val value = asCharSequence().toString()
                val newline = value.indexOf('\n')
                when {
                    '\r' in value || newline != value.lastIndexOf('\n') -> revertAllChanges()
                    newline < 0 -> vault.changeInput(value)
                    else -> {
                        val line = value.removeRange(newline, newline + 1)
                        if (line.isNotBlank()) {
                            vault.changeInput(line)
                            vault.submitTask(added)
                        }
                        if (vault.draft?.value == "") delete(0, length) else revertAllChanges()
                    }
                }
            },
            lineLimits = TextFieldLineLimits.MultiLine(maxHeightInLines = 1),
            supportingText = if (retry) ({ Text(active.queued.joinToString("\n")) }) else null,
            placeholder = { Text(text(TextKey.ADD_TASK)) }, shape = RectangleShape)
        Tool(TextKey.ADD, "plus", field.text.isNotBlank() || retry, ::add)
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}

@Composable
private fun TaskActions(vault: Vault, source: String, row: TaskRow, options: TaskOptions,
                        menu: TextKey?, show: (TextKey?) -> Unit) {
    val line = row.line
    DropdownMenu(menu == TextKey.EDIT_TASK, { show(null) }) {
        DropdownMenuItem({ Text(text(TextKey.EDIT_TASK)) }, {
            show(null)
            if (vault.source == source) vault.beginTask(line)
        })
        DropdownMenuItem({ Text(text(TextKey.PRIORITY)) }, { show(TextKey.PRIORITY) })
        DropdownMenuItem({ Text(text(TextKey.CREATED)) }, { show(TextKey.CREATED) })
        DropdownMenuItem({ Text(text(TextKey.ADD_SUBTASK)) }, { show(null); vault.beginSubtask(source, line) })
        DropdownMenuItem({ Text(text(TextKey.DELETE), color = rgba(colors().danger)) }, {
            show(null)
            removeTask(vault, source, line, options)
        })
    }
    TaskFields(menu, row.priority, row.date, line, { show(null) }) { edit -> vault.transform(source, edit) }
}

@Composable
private fun TaskFields(menu: TextKey?, priority: String, date: String, line: ULong,
                       close: () -> Unit, apply: ((String) -> String?) -> Unit) {
    fun change(edit: (String) -> String?) {
        close()
        apply(edit)
    }
    DropdownMenu(menu == TextKey.PRIORITY, { close() }) {
        listOf("", "A", "B", "C", "D", "E").forEach { letter ->
            SelectableDropdownMenuItem(letter == priority, {
                change { setTaskPriority(it, line, letter) }
            }, { Text(letter.ifEmpty { text(TextKey.NO_PRIORITY) }) }, MenuDefaults.itemShapes(),
                selectedLeadingIcon = { Pixel("check", Tokens.iconSm) })
        }
    }
    if (menu == TextKey.CREATED) {
        val selected = rememberDatePickerState(initialSelectedDateMillis = date.takeIf { it.isNotEmpty() }
            ?.let { LocalDate.parse(it).toEpochDay() * MILLIS_PER_DAY })
        DatePickerDialog(onDismissRequest = { close() },
            confirmButton = {
                TextButton({
                    val day = selected.selectedDateMillis ?: return@TextButton
                    change { setTaskDate(it, line, LocalDate.ofEpochDay(day / MILLIS_PER_DAY).toString()) }
                }, enabled = selected.selectedDateMillis != null) { Text(text(TextKey.SAVE)) }
            }, dismissButton = {
                Row {
                    if (date.isNotEmpty()) TextButton({ change { setTaskDate(it, line, "") } }, colors = destructiveButtonColors()) {
                        Text(text(TextKey.REMOVE))
                    }
                    TextButton({ close() }, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) }
                }
            }) { DatePicker(selected) }
    }
}

private fun removeTask(vault: Vault, source: String, line: ULong, options: TaskOptions, template: String = source) {
    var deletion: TaskDeletion? = null
    vault.transform(source, {
        // Identify the original subtree even when the new text looks like task syntax.
        deletion = deleteTask(template, line)?.copy(original = it)
        deletion?.source
    }) {
        options.deletion = deletion
        options.collapsed.clear()
    }
}

private const val MILLIS_PER_DAY = 86_400_000L
