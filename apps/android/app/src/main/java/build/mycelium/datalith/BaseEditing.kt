@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.core.content.edit
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.toArgb
import build.mycelium.datalith.core.*
import androidx.activity.compose.BackHandler
import androidx.compose.ui.focus.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.TextFieldLineLimits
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
    private val cell = input.row.cells[input.column]
    val original = cell.raw
    val keyboard = if (cell.valueType == BaseValueType.NUMBER) androidx.compose.ui.text.input.KeyboardType.Decimal
        else androidx.compose.ui.text.input.KeyboardType.Text
    val value = TextFieldState(original, TextRange(0, original.length))
    var expected by mutableStateOf<String?>(null)
    var failure by mutableStateOf<String?>(null)
    val issue get() = validation ?: failure
    val validation get() = data.request.cellError(input.row.index, input.column.toUInt(), value.text.toString())
}

@Composable
fun CellSession(writer: BaseWriter, edit: CellDraft) {
    RejectFeedback(edit.failure)
    LaunchedEffect(edit.value.text) { if (edit.expected != null) edit.failure = null }
    val folder = LocalFiles.current.folder
    val input = edit.input
    LaunchedEffect(edit) {
        try {
            edit.expected = withContext(Dispatchers.IO) { folder.vault.readText(input.row.path) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            edit.failure = "This file is unavailable."
        }
    }
    SaveOnLeave { writer.finishCell() }
    BackHandler { writer.finishCell() }
    edit.issue?.let { problem ->
        Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
            Text(problem, Modifier.weight(1f), color = colors.danger.readableOn(colors.surface))
            IconButton({ writer.cell = null }, enabled = !writer.busy) { PixelIcon("close", "Cancel") }
        }
        if (!WindowInsets.isImeVisible) Spacer(Modifier.height(pageBottom()))
    }
}

@Composable
fun CellEditor(writer: BaseWriter, edit: CellDraft) {
    val focus = remember(edit) { FocusRequester() }
    val reveal = remember(edit) { BringIntoViewRequester() }
    val density = LocalDensity.current
    val ime = WindowInsets.ime.getBottom(density)
    var bounds by remember(edit) { mutableStateOf(Rect.Zero) }
    LaunchedEffect(ime, bounds) {
        if (ime > 0 && !bounds.isEmpty) reveal.bringIntoView(bounds)
    }
    val ready = edit.expected != null && !writer.busy
    LaunchedEffect(edit) { focus.requestFocus() }
    Row(Modifier.fillMaxWidth().bringIntoViewRequester(reveal).onSizeChanged {
        bounds = Rect(0f, 0f, it.width.toFloat(), it.height + with(density) { 24.dp.toPx() })
    }.border(Tokens.focusWidth, colors.accent).padding(start = Tokens.fib13),
        verticalAlignment = Alignment.CenterVertically) {
        androidx.compose.foundation.text.BasicTextField(
            edit.value,
            Modifier.weight(1f).focusRequester(focus), readOnly = writer.busy,
            lineLimits = TextFieldLineLimits.SingleLine, textStyle = styles.uiSecondary.copy(color = colors.text),
            cursorBrush = androidx.compose.ui.graphics.SolidColor(colors.accent),
            keyboardOptions = KeyboardOptions(keyboardType = edit.keyboard, imeAction = ImeAction.Done, autoCorrectEnabled = false),
            onKeyboardAction = { writer.finishCell() },
        )
        IconButton({ writer.finishCell() }, enabled = ready && edit.validation == null) {
            PixelIcon("check", "Save value", colors.accent)
        }
    }
}

@Composable
fun YamlEditor(page: Page, info: BaseInfo?, close: () -> Unit, saved: () -> Unit) {
    val commands = LocalFiles.current
    val prefs = LocalContext.current.vaultState(requireNotNull(commands.folder.provider).tree)
    val key = "yaml/" + page.entry.path
    val pending = remember { prefs.getString(key, null)?.let { org.json.JSONObject(it) } }
    val original = remember { pending?.getString("original") ?: page.text.orEmpty() }
    val draft = remember {
        val source = pending?.getString("draft") ?: original
        val error = validateBase(source)
        val cursor = if (error == null) yamlViewEnd(source, info?.selected ?: 0u) else yamlLineEnd(source, error.line.toInt() - 1)
        Draft(Page(page.entry, source = source), cursor)
    }
    val context = LocalContext.current
    val mono = styles.codeResource
    val field = remember { SourceField(context, draft, yaml = true).apply { typeface = resources.getFont(mono) } }
    var failure by remember { mutableStateOf<Exception?>(null) }
    var discard by remember { mutableStateOf(false) }
    fun clear() { prefs.edit { remove(key) } }
    fun exit() { clear(); close() }
    val cancel: () -> Unit = { if (draft.source == original) exit() else discard = true }
    LaunchedEffect(draft) {
        snapshotFlow { draft.source }.collect { text ->
            if (text == original) clear()
            else {
                val json = org.json.JSONObject().put("original", original).put("draft", text)
                prefs.edit { putString(key, json.toString()) }
            }
        }
    }
    val source = draft.source
    val issue by key(source) {
        produceState<BaseIssue?>(null) {
            delay(85)
            value = withContext(Dispatchers.Default) { validateBase(source) }
        }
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
                val current = draft.source.take(draft.start).count { it == '\n' } + 1
                val error = issue?.takeUnless { it.line.toInt() == current }
                AndroidView({ field.apply { post { keyboard(true); positionYaml() } } },
                    Modifier.weight(1f).centeredWidth(Tokens.measure).padding(horizontal = Tokens.marginAndroid), update = {
                        it.style(palette)
                        it.showYamlIssue(error?.line?.toInt(), palette)
                        it.isEnabled = !commands.bases.busy
                    })
                val words = remember(draft.source, draft.start, draft.end, info) {
                    if (draft.start == draft.end) {
                        val help = baseYamlHelp(draft.source, draft.start.toUInt(), info?.columns.orEmpty().map { it.source })
                        help.words.map { YamlWord(draft.start - help.prefix.toInt(), it) }
                    } else emptyList()
                }
                YamlSuggestions(field, words)
                if (error != null) {
                    Text("Line ${error.line} · ${error.message}", Modifier.clickable {
                        field.setSelection(yamlLineEnd(draft.source, error.line.toInt() - 1))
                        field.positionYaml()
                    }.padding(Tokens.fib13), color = colors.danger.readableOn(colors.surface))
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = Tokens.fib8),
                    horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
                    Surface(Modifier.weight(1f), shape = CircleShape, shadowElevation = Tokens.fib3,
                        color = colors.surfaceControl, contentColor = colors.text) { YamlBar(field) }
                    ConfirmButton("Save YAML", enabled = !commands.bases.busy) {
                        val next = draft.source
                        commands.bases.saveYaml(page, original, next, { clear(); saved() }) { failure = it }
                    }
                }
            }
        }
    }
    RejectFeedback(failure)
    failure?.let { error ->
        val dismiss = { failure = null }
        if (error is VaultException.Conflict) {
            VersionChoices(page.entry.title, "The file changed while you were writing. Which version do you want to keep?",
                dismiss) { copy ->
                dismiss()
                commands.bases.resolveYaml(page, draft.source.takeIf { copy }, ::exit) { failure = it }
            }
        } else AlertDialog(dismiss, title = { Text("Couldn’t Save Base") }, text = { Text(error.vaultMessage()) },
            confirmButton = { TextButton(dismiss) { Text("OK") } })
    }
    if (discard) AlertDialog({ discard = false }, title = { Text("Discard changes?") },
        confirmButton = { TextButton(::exit) { Text("Discard") } },
        dismissButton = { TextButton({ discard = false }) { Text("Keep Editing") } })
}

@Composable
private fun YamlBar(field: SourceField) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Key("indent", "Indent") { field.indentYaml(true) }
        Key("outdent", "Outdent") { field.indentYaml(false) }
        TextButton({ field.insert(": ") }, Modifier.weight(1f)) { Text(":", style = styles.code, color = colors.text) }
        TextButton({ field.toggleDash() }, Modifier.weight(1f)) { Text("-", style = styles.code, color = colors.text) }
        Key("undo", "Undo", enabled = field.undoAvailable) { field.onTextContextMenuItem(android.R.id.undo) }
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

private fun SourceField.positionYaml() {
    post {
        val lines = layout ?: return@post
        val top = lines.getLineTop(lines.getLineForOffset(selectionStart))
        scrollTo(0, (top - (70 * resources.displayMetrics.density).toInt()).coerceIn(0, (lines.height - height).coerceAtLeast(0)))
    }
}

@Composable
private fun YamlSuggestions(field: SourceField, words: List<YamlWord>) {
    if (words.isEmpty()) return
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Tokens.fib13),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        words.forEach { word ->
            SuggestionChip(onClick = {
                field.setSelection(word.start, field.selectionEnd)
                field.insert(word.value)
            }, label = { Text(word.value.removeSuffix(": ")) })
        }
    }
}

private fun SourceField.toggleDash() {
    val start = text.lastIndexOf('\n', selectionStart - 1) + 1
    val indent = text.substring(start).takeWhile { it == ' ' }.length
    val at = start + indent
    val remove = text.startsWith("- ", at)
    val cursor = maxOf(at, selectionStart + if (remove) -2 else 2).toUInt()
    val next = text.toString().replaceRange(at, at + if (remove) 2 else 0, if (remove) "" else "- ")
    applyChange(EditorChange(next, cursor, cursor))
}

private class ErrorBackground(color: Int) : android.text.style.BackgroundColorSpan(color)

private fun SourceField.showYamlIssue(line: Int?, palette: Colors) {
    val source = text.toString()
    val old = text.getSpans(0, text.length, ErrorBackground::class.java)
    old.forEach(text::removeSpan)
    if (line == null) return
    val end = yamlLineEnd(source, line - 1)
    val start = source.lastIndexOf('\n', end - 1) + 1
    if (end > start) text.setSpan(ErrorBackground(palette.danger.copy(alpha = .2f).toArgb()), start, end,
        android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}
