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

fun LazyListScope.checklist(vault: Vault, options: TaskOptions, list: TaskList, highlighted: Int?) {
    item {
        Column(Modifier.padding(horizontal = Tokens.space4, vertical = Tokens.space2)
            .semantics { liveRegion = LiveRegionMode.Polite }) {
            Text(list.progress, style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
            if (options.active) Text(text(TextKey.FILTERED) + options.label, color = rgba(colors().textLink))
            if (options.search) OutlinedTextField(options.query, { options.query = it }, shape = RectangleShape,
                placeholder = { Text(text(TextKey.SEARCH)) })
            if (list.rows.isEmpty()) Text(text(TextKey.NO_TASKS))
        }
    }
    itemsIndexed(list.rows, key = { _, row -> row.line.toLong() }) { index, row ->
        Column(Modifier.animateItem().passage(highlighted == index + 2)) {
            TaskItem(row, vault)
            HorizontalDivider(color = rgba(colors().hairline))
        }
    }
}

@Composable
private fun TaskItem(row: TaskRow, vault: Vault) {
    val fonts = LocalFonts.current
    val palette = colors()
    val feedback = LocalHapticFeedback.current
    var editing by remember { mutableStateOf(false) }
    val ink = when (row.priority) {
        "A" -> palette.prioAInk
        "B" -> palette.prioBInk
        "C" -> palette.prioCInk
        "D" -> palette.prioDInk
        else -> palette.prioEInk
    }
    Row(Modifier.fillMaxWidth().padding(start = if (row.nested) Tokens.space6 else Tokens.spaceHalf, end = Tokens.space4)) {
        Box(Modifier.size(Tokens.rowAndroid).semantics { contentDescription = row.description }
            .toggleable(row.done, enabled = !vault.readOnly, role = Role.Checkbox) { checked ->
                vault.save(toggleTask(vault.source, row.line, LocalDate.now().toString())) {
                    feedback.performHapticFeedback(if (checked) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
                }
            }, contentAlignment = Alignment.Center) {
            val control = Modifier.size(Tokens.iconMd + Tokens.borderWidth)
            val alpha = if (vault.readOnly) Tokens.opacityDisabled else 1f
            if (row.done) {
                Box(control.background(rgba(palette.accent).copy(alpha = alpha)), contentAlignment = Alignment.Center) {
                    Pixel("check", Tokens.iconSm, rgba(palette.textOnAccent))
                }
            } else Box(control.border(Tokens.borderWidth, rgba(palette.textMuted).copy(alpha = alpha)))
        }
        Text(if (row.priority.isEmpty()) "" else "(${row.priority})",
            Modifier.widthIn(min = Tokens.space8).padding(top = Tokens.space3, end = Tokens.space2),
            style = fonts.body(14, bold = true), color = rgba(ink))
        Column(Modifier.weight(1f).clickable(enabled = !vault.readOnly) { editing = true }
            .heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.space3)) {
            Text(row.description, style = fonts.body(),
                color = rgba(palette.text).copy(alpha = if (row.done) Tokens.opacityDone else 1f),
                textDecoration = if (row.done) TextDecoration.LineThrough else null)
            if (row.tags.isNotEmpty()) Text(row.tags, color = rgba(palette.textMuted), style = fonts.body(14))
            if (row.date.isNotEmpty()) Text(row.date, color = rgba(palette.textMuted), style = fonts.body(14))
        }
    }
    if (editing) TaskSheet(vault, row) { editing = false }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TaskSheet(vault: Vault, row: TaskRow, close: () -> Unit) {
    val original = remember { vault.source.lines()[row.line.toInt()].trim() }
    var value by remember { mutableStateOf(original) }
    val cancel by rememberUpdatedState(confirmDiscard({ value != original }, close))
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden, confirmValueChange = { target ->
        if (target == SheetValue.Hidden && value != original) {
            cancel()
            false
        } else true
    })
    ModalBottomSheet(onDismissRequest = cancel, sheetState = sheet) {
        Column(Modifier.padding(Tokens.space4).imePadding()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Tool(TextKey.CLOSE, "close", action = cancel)
                Text(text(TextKey.EDIT_TASK), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                TextButton({ vault.save(editTask(vault.source, row.line, value), close) }, colors = neutralButtonColors(), enabled = value.isNotBlank()) {
                    Text(text(TextKey.SAVE))
                }
            }
            OutlinedTextField(value, { value = it }, Modifier.fillMaxWidth(), singleLine = true, shape = RectangleShape)
        }
    }
}

@Composable
fun TaskInput(modifier: Modifier, close: () -> Unit, submit: (String, () -> Unit) -> Unit) {
    var value by remember { mutableStateOf("") }
    val cancel = confirmDiscard({ value.isNotEmpty() }, close)
    BackHandler(onBack = cancel)
    val focus = remember { FocusRequester() }
    fun add() {
        if (value.isNotBlank()) submit(value) { value = ""; focus.requestFocus() }
    }
    Row(modifier.fillMaxWidth().background(rgba(colors().surface)).padding(vertical = Tokens.space2),
        verticalAlignment = Alignment.CenterVertically) {
        Tool(TextKey.CLOSE, "close", action = cancel)
        OutlinedTextField(value, { value = it }, Modifier.weight(1f).focusRequester(focus), singleLine = true,
            placeholder = { Text(text(TextKey.ADD_TASK)) }, shape = RectangleShape,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { add() }))
        Tool(TextKey.ADD, "plus", value.isNotBlank(), ::add)
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}
