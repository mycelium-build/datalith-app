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
import androidx.activity.compose.BackHandler
import androidx.compose.ui.focus.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.platform.LocalView
import androidx.compose.foundation.shape.CircleShape
import androidx.core.view.WindowCompat
import kotlinx.coroutines.*

@Composable
fun CellEditor(actions: BaseActions, input: SelectedCell) {
    val data = actions.data
    val raw = input.row.cells[input.column].raw
    var value by remember(input) {
        mutableStateOf(TextFieldValue(raw, TextRange(0, raw.length)))
    }
    val issue = data.request.cellError(input.row.index, input.column.toUInt(), value.text)
    val focus = remember { FocusRequester() }
    var expected by remember(input) { mutableStateOf<String?>(null) }
    LaunchedEffect(input) {
        try {
            expected = withContext(Dispatchers.IO) { actions.commands.folder.vault.readText(input.row.path) }
            focus.requestFocus()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            actions.commands.notifyUser("This file is unavailable.")
            actions.selected = null
        }
    }
    val ready = expected != null && issue == null && !actions.commands.bases.busy
    fun finish() {
        if (!ready) return
        val before = expected ?: return
        val replacement = value.text
        actions.commands.bases.applyEdit(actions, input.row.path) {
            data.request.editCell(input.row.index, input.column.toUInt(), before, replacement)
        }
    }
    EditSheet(value.text != raw, "Discard this value?", { actions.selected = null }, actions.commands.bases.busy) {
        Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13).imePadding(), verticalAlignment = Alignment.CenterVertically) {
            TextField(value, { value = it }, Modifier.weight(1f).focusRequester(focus),
                enabled = !actions.commands.bases.busy,
                singleLine = true, shape = MaterialTheme.shapes.medium, colors = findColors(),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { finish() }),
                label = { Text(input.row.path.substringAfterLast('/') + " · " + data.names[input.column]) },
                isError = issue != null, supportingText = { issue?.let { Text(it) } })
            FilledIconButton(::finish, enabled = ready) { PixelIcon("check", "Save value") }
        }
    }
}

@Composable
fun YamlEditor(page: Page, close: () -> Unit) {
    val commands = LocalFiles.current
    val original = remember { page.text.orEmpty() }
    val draft = remember { Draft(Page(page.entry, source = original), 0) }
    val context = LocalContext.current
    val mono = styles.codeResource
    val field = remember { SourceField(context, draft, yaml = true).apply { typeface = resources.getFont(mono) } }
    var discard by remember { mutableStateOf(false) }
    val cancel: () -> Unit = { if (draft.source == original) close() else discard = true }
    val issue by produceState<BaseIssue?>(null, draft.source) {
        delay(150)
        value = withContext(Dispatchers.Default) { validateBase(draft.source) }
    }
    Dialog(cancel, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize()) {
            val palette = colors
            val window = (LocalView.current.parent as? DialogWindowProvider)?.window
            if (window != null) SideEffect {
                val bars = WindowCompat.getInsetsController(window, window.decorView)
                bars.isAppearanceLightStatusBars = !palette.dark
                bars.isAppearanceLightNavigationBars = !palette.dark
            }
            Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(cancel) { PixelIcon("close", "Cancel") }
                    Text(page.entry.displayTitle, Modifier.weight(1f), style = styles.uiStrong)
                }
                AndroidView({ field.apply { post { keyboard(true) } } },
                    Modifier.weight(1f).fillMaxWidth().padding(horizontal = Tokens.fib13), update = { it.style(palette) })
                issue?.let { error ->
                    Text("Line ${error.line} · ${error.message}", Modifier.clickable {
                        val layout = field.layout ?: return@clickable
                        field.setSelection(layout.getLineStart((error.line.toInt() - 1).coerceIn(0, layout.lineCount - 1)))
                    }.padding(Tokens.fib13), color = colors.danger)
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8),
                    horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
                    Surface(Modifier.weight(1f), shape = CircleShape, shadowElevation = Tokens.fib3,
                        color = colors.surfaceControl, contentColor = colors.text) { YamlBar(field) }
                    FilledIconButton({
                        val next = draft.source
                        if (validateBase(next) == null) commands.bases.saveYaml(page, original, next, close)
                    }, Modifier.size(Tokens.barAndroid), enabled = issue == null && !commands.bases.busy) {
                        PixelIcon("check", "Save YAML")
                    }
                }
            }
        }
    }
    if (discard) AlertDialog({ discard = false }, title = { Text("Discard YAML changes?") },
        confirmButton = { TextButton(close) { Text("Discard") } },
        dismissButton = { TextButton({ discard = false }) { Text("Keep editing") } })
}

@Composable
private fun YamlBar(field: SourceField) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Key("indent", "Indent") { field.indentYaml(true) }
        Key("outdent", "Outdent") { field.indentYaml(false) }
        listOf(":", "-").forEach { symbol ->
            TextButton({ field.insert(symbol) }, Modifier.weight(1f)) { Text(symbol, style = styles.code, color = colors.text) }
        }
        Key("undo", "Undo") { field.onTextContextMenuItem(android.R.id.undo) }
        Key("redo", "Redo", enabled = field.canRedo) { field.onTextContextMenuItem(android.R.id.redo) }
    }
}

private fun SourceField.indentYaml(indent: Boolean) {
    val start = text.lastIndexOf('\n', minOf(selectionStart, selectionEnd) - 1) + 1
    val end = text.indexOf('\n', maxOf(selectionStart, selectionEnd)).let { if (it < 0) text.length else it }
    val replacement = text.substring(start, end).split('\n').joinToString("\n") {
        if (indent) "  $it" else it.removePrefix("  ")
    }
    text.replace(start, end, replacement)
}
