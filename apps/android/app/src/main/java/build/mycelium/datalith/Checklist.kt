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
            if (options.search) OutlinedTextField(options.query, { options.query = it }, shape = RectangleShape,
                placeholder = { Text(text(TextKey.SEARCH)) })
            if (list.rows.isEmpty()) Text(text(TextKey.NO_TASKS))
        }
    }
    itemsIndexed(list.rows, key = { _, row -> row.line.toLong() }) { index, row ->
        Column(Modifier.animateItem().passage(highlighted == index + 2)) {
            TaskItem(row, vault, source)
            HorizontalDivider(color = rgba(colors().hairline))
        }
    }
}

@Composable
private fun TaskItem(row: TaskRow, vault: Vault, source: String) {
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
    Row(Modifier.fillMaxWidth().padding(start = if (row.nested) Tokens.space6 else Tokens.spaceHalf, end = Tokens.space4)) {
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
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TaskSheet(vault: Vault, draft: Draft) {
    val original = remember { draft.expected.lines()[requireNotNull(draft.line).toInt()].trim() }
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
                Text(text(TextKey.EDIT_TASK), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                TextButton({ vault.submitTask {} }, colors = neutralButtonColors(), enabled = !vault.busy && value.isNotBlank()) {
                    Text(text(TextKey.SAVE))
                }
            }
            OutlinedTextField(value, vault::changeInput, Modifier.fillMaxWidth(), enabled = !vault.busy, singleLine = true, shape = RectangleShape)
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
