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

class CellDraft(val input: SelectedCell, val data: BaseData) {
    val original = input.row.cells[input.column].raw
    var value by mutableStateOf(TextFieldValue(original, TextRange(0, original.length)))
    var expected by mutableStateOf<String?>(null)
    var failure by mutableStateOf<String?>(null)
    val issue get() = failure ?: validation
    val validation get() = data.request.cellError(input.row.index, input.column.toUInt(), value.text)
}

@Composable
fun CellEditor(writer: BaseWriter, edit: CellDraft) {
    val folder = LocalFiles.current.folder
    val input = edit.input
    val focus = remember(edit) { FocusRequester() }
    LaunchedEffect(edit) {
        try {
            edit.expected = withContext(Dispatchers.IO) { folder.vault.readText(input.row.path) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            edit.failure = "This file is unavailable."
        }
    }
    val ready = edit.expected != null && !writer.busy
    LaunchedEffect(edit, ready) { if (ready) focus.requestFocus() }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle, writer) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_PAUSE) writer.finishCell()
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    BackHandler { writer.finishCell() }
    val issue = edit.issue
    val label = input.row.path.substringAfterLast('/').substringBeforeLast('.') + " · " + edit.data.names[input.column]
    Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib8, vertical = Tokens.fib5),
        verticalAlignment = Alignment.CenterVertically) {
        IconButton({ writer.cell = null }, enabled = !writer.busy) { PixelIcon("close", "Cancel") }
        TextField(edit.value, { edit.value = it; edit.failure = null }, Modifier.weight(1f).focusRequester(focus),
            enabled = ready, singleLine = true, shape = MaterialTheme.shapes.medium, colors = findColors(),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done, autoCorrectEnabled = false),
            keyboardActions = KeyboardActions(onDone = { writer.finishCell() }),
            label = { Text(label) }, isError = issue != null,
            supportingText = issue?.let { { Text(it) } })
        FilledIconButton({ writer.finishCell() }, enabled = ready && issue == null) { PixelIcon("check", "Save value") }
    }
}

@Composable
fun YamlEditor(page: Page, close: () -> Unit, saved: () -> Unit) {
    val commands = LocalFiles.current
    val original = remember { page.text.orEmpty() }
    val draft = remember { Draft(Page(page.entry, source = original), 0) }
    val context = LocalContext.current
    val mono = styles.codeResource
    val field = remember { SourceField(context, draft, yaml = true).apply { typeface = resources.getFont(mono) } }
    var failure by remember { mutableStateOf<String?>(null) }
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
                        if (validateBase(next) == null) commands.bases.saveYaml(page, original, next, saved) { failure = it }
                    }, Modifier.size(Tokens.barAndroid), enabled = issue == null && !commands.bases.busy) {
                        PixelIcon("check", "Save YAML")
                    }
                }
            }
        }
    }
    failure?.let { message ->
        AlertDialog({ failure = null }, title = { Text("Could Not Save") }, text = { Text(message) },
            confirmButton = { TextButton({ failure = null }) { Text("OK") } })
    }
    if (discard) AlertDialog({ discard = false }, title = { Text("Discard changes?") },
        confirmButton = { TextButton(close) { Text("Discard") } },
        dismissButton = { TextButton({ discard = false }) { Text("Keep Editing") } })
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
