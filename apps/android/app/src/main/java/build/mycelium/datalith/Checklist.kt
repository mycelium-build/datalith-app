package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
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
        Column(Modifier.weight(1f).clickable(enabled = vault.canEdit) { if (vault.source == source) vault.beginTask(row.line) }
            .heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.space3)) {
            Text(row.description, style = fonts.body(),
                color = rgba(palette.text).copy(alpha = if (row.done) Tokens.opacityDone else 1f),
                textDecoration = if (row.done) TextDecoration.LineThrough else null)
            if (row.tags.isNotEmpty()) Text(row.tags, color = rgba(palette.textMuted), style = fonts.body(14))
            if (row.date.isNotEmpty()) Text(row.date, color = rgba(palette.textMuted), style = fonts.body(14))
        }
        if (vault.canEdit) TaskActions(vault, source, row, options)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TaskSheet(vault: Vault, draft: Draft, options: TaskOptions) {
    val child = draft.input == Input.SUBTASK
    val original = remember { if (child) "" else draft.expected.split('\n')[requireNotNull(draft.line).toInt()].trim() }
    val value by rememberUpdatedState(draft.value)
    val cancel by rememberUpdatedState(confirmDiscard({ value != original }, vault::endInput))
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden, confirmValueChange = { target ->
        if (target == SheetValue.Hidden && value != original) {
            cancel()
            false
        } else true
    })
    ModalBottomSheet(onDismissRequest = cancel, sheetState = sheet) {
        Column(Modifier.padding(Tokens.space4).imePadding()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Tool(TextKey.CLOSE, "close", !vault.busy, cancel)
                Text(text(if (child) TextKey.ADD_SUBTASK else TextKey.EDIT_TASK), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                TextButton({ vault.submitTask { if (child) { options.collapsed.clear(); options.reset() } } }, colors = neutralButtonColors(), enabled = !vault.busy && value.isNotBlank()) {
                    Text(text(TextKey.SAVE))
                }
            }
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            OutlinedTextField(value, vault::changeInput, Modifier.fillMaxWidth().focusRequester(focus),
                enabled = !vault.busy && vault.canEdit, singleLine = true, shape = RectangleShape)
        }
    }
}

@Composable
fun TaskInput(vault: Vault, modifier: Modifier, added: () -> Unit) {
    val value = requireNotNull(vault.draft).value
    val cancel = confirmDiscard({ value.isNotEmpty() }, vault::endInput)
    BackHandler(enabled = !vault.busy, onBack = cancel)
    val focus = remember { FocusRequester() }
    fun add() {
        if (value.isNotBlank()) vault.submitTask { added(); focus.requestFocus() }
    }
    Row(modifier.fillMaxWidth().background(rgba(colors().surface)).padding(vertical = Tokens.space2),
        verticalAlignment = Alignment.CenterVertically) {
        Tool(TextKey.CLOSE, "close", !vault.busy, cancel)
        OutlinedTextField(value, vault::changeInput, Modifier.weight(1f).focusRequester(focus), readOnly = vault.busy || !vault.canEdit, singleLine = true,
            placeholder = { Text(text(TextKey.ADD_TASK)) }, shape = RectangleShape,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { add() }))
        Tool(TextKey.ADD, "plus", value.isNotBlank(), ::add)
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}

@Composable
private fun TaskActions(vault: Vault, source: String, row: TaskRow, options: TaskOptions) {
    var menu by remember(source, row.line) { mutableStateOf<TextKey?>(null) }
    val line = row.line
    fun change(edit: (String) -> String?) {
        menu = null
        vault.transform(source, edit)
    }
    Box {
        Tool(TextKey.EDIT_TASK, "ellipsis", !vault.busy && !vault.composing) { menu = TextKey.EDIT_TASK }
        DropdownMenu(menu == TextKey.EDIT_TASK, { menu = null }) {
            DropdownMenuItem({ Text(text(TextKey.EDIT_TASK)) }, {
                menu = null
                if (vault.source == source) vault.beginTask(line)
            })
            DropdownMenuItem({ Text(text(TextKey.PRIORITY)) }, { menu = TextKey.PRIORITY })
            DropdownMenuItem({ Text(text(TextKey.CREATED)) }, { menu = TextKey.CREATED })
            DropdownMenuItem({ Text(text(TextKey.ADD_SUBTASK)) }, { menu = null; vault.beginSubtask(source, line) })
            DropdownMenuItem({ Text(text(TextKey.DELETE)) }, { menu = TextKey.DELETE })
        }
        DropdownMenu(menu == TextKey.PRIORITY, { menu = null }) {
            listOf("", "A", "B", "C", "D", "E").forEach { letter ->
                SelectableDropdownMenuItem(letter == row.priority, {
                    change { setTaskPriority(it, line, letter) }
                }, { Text(letter.ifEmpty { text(TextKey.NO_PRIORITY) }) }, MenuDefaults.itemShapes(),
                    selectedLeadingIcon = { Pixel("check", Tokens.iconSm) })
            }
        }
    }
    if (menu == TextKey.CREATED) {
        val selected = rememberDatePickerState(initialSelectedDateMillis = row.date.takeIf { it.isNotEmpty() }
            ?.let { LocalDate.parse(it).toEpochDay() * MILLIS_PER_DAY })
        DatePickerDialog(onDismissRequest = { menu = null },
            confirmButton = {
                TextButton({
                    val day = selected.selectedDateMillis ?: return@TextButton
                    change { setTaskDate(it, line, LocalDate.ofEpochDay(day / MILLIS_PER_DAY).toString()) }
                }, enabled = selected.selectedDateMillis != null) { Text(text(TextKey.SAVE)) }
            }, dismissButton = {
                Row {
                    if (row.date.isNotEmpty()) TextButton({ change { setTaskDate(it, line, "") } }, colors = destructiveButtonColors()) {
                        Text(text(TextKey.REMOVE))
                    }
                    TextButton({ menu = null }, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) }
                }
            }) { DatePicker(selected) }
    }
    if (menu == TextKey.DELETE) AlertDialog(onDismissRequest = { menu = null },
        title = { Text(text(TextKey.DELETE)) },
        text = { Text(row.description) },
        confirmButton = {
            TextButton({
                menu = null
                var deletion: TaskDeletion? = null
                vault.transform(source, {
                    deletion = deleteTask(it, line)
                    deletion?.source
                }) {
                    options.deletion = deletion
                    options.collapsed.clear()
                }
            }, colors = destructiveButtonColors()) { Text(text(TextKey.DELETE)) }
        },
        dismissButton = { TextButton({ menu = null }, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) } })
}

private const val MILLIS_PER_DAY = 86_400_000L
