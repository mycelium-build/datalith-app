package build.mycelium.datalith

import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.compose.ui.platform.LocalView
import android.view.KeyEvent.*
import android.view.inputmethod.InputConnectionWrapper
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.animation.core.animate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextLayoutResult
import kotlin.math.roundToInt
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.input.ImeAction
import build.mycelium.datalith.core.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private data class Selection(val source: String, val range: TextRange) {
    val start = range.min.toUInt()
    val end = range.max.toUInt()

    fun edit(key: TextKey, markdown: Boolean): EditorChange? = when (key) {
        TextKey.COLON, TextKey.DASH -> {
            val value = source.replaceRange(range.min, range.max, if (key == TextKey.COLON) ":" else "-")
            EditorChange(value, start + 1u, start + 1u)
        }
        TextKey.BOLD -> applyNoteAction(source, start, end, NoteAction.BOLD)
        TextKey.ITALIC -> applyNoteAction(source, start, end, NoteAction.ITALIC)
        TextKey.LINK -> applyNoteAction(source, start, end, NoteAction.WIKI_LINK)
        TextKey.INDENT, TextKey.OUTDENT -> if (markdown) indentList(source, start, end, key == TextKey.OUTDENT)
            else indentYaml(source, range, key == TextKey.OUTDENT)
        TextKey.HEADING -> applyNoteAction(source, start, end, NoteAction.CYCLE_HEADING)
        TextKey.ADD_TASK -> applyNoteAction(source, start, end, NoteAction.TASK)
        else -> null
    }
}

private data class Commands(
    val styles: ActiveStyles,
    val actions: List<NoteAction>,
    val indentation: ListIndentation?,
    val links: List<LinkSuggestion>,
)

@Composable
private fun WritingBar(
    vault: Vault, editor: Editor, focus: FocusRequester, keyboard: WritingKeyboard,
    panel: Boolean, showPanel: (Boolean) -> Unit,
) {
    val field = editor.field
    val current = Selection(field.text.toString(), field.selection)
    val scope = rememberCoroutineScope()
    val path = vault.current?.path ?: return
    var finding by remember { mutableStateOf(false) }
    val catalog = vault.catalog
    val commands = produceState<Commands?>(null, current, vault.indexState, vault.generation) {
        if (editor.markdown) value = withContext(Dispatchers.Default) {
            val styles = activeStyles(current.source, current.start, current.end)
            val actions = activeNoteActions(current.source, current.start, current.end)
            val indentation = if (styles.list || actions.any { it == NoteAction.TASK || it == NoteAction.BULLET || it == NoteAction.NUMBER }) listIndentation(current.source, current.start, current.end) else null
            val links = if (current.range.collapsed && "[[" in current.source) {
                runCatching { catalog?.linkSuggestions(path, current.source, current.start) }.getOrNull().orEmpty()
            } else emptyList()
            Commands(styles, actions, indentation, links)
        }
    }.value
    val active = commands?.styles
    val list = commands?.indentation
    val enabled = !vault.busy && !vault.showFiles && vault.canEdit
    fun perform(key: TextKey, link: LinkSuggestion? = null, action: NoteAction? = null) {
        keyboard.finishWord(field)
        val target = Selection(field.text.toString(), field.selection)
        when (key) {
            TextKey.UNDO -> editor.undo()
            TextKey.REDO -> editor.redo()
            TextKey.FORMAT, TextKey.SHOW_KEYBOARD -> { finding = false; focus.requestFocus(); showPanel(key == TextKey.FORMAT) }
            TextKey.FIND_IN_NOTE -> { showPanel(false); finding = true }
            TextKey.LINE_START, TextKey.LINE_END, TextKey.PREVIOUS_WORD, TextKey.NEXT_WORD -> field.moveCaret(key)
            TextKey.SAVE -> vault.finishEditing()
            else -> scope.launch {
                val change = withContext(Dispatchers.Default) {
                    if (link != null) runCatching { catalog?.acceptLink(path, target.source, target.start, link.path) }.getOrNull()
                    else if (action != null) applyNoteAction(target.source, target.start, target.end, action)
                    else target.edit(key, editor.markdown)
                }
                if (change != null && vault.editor === editor && !vault.busy && vault.canEdit &&
                    field.composition == null && field.selection == target.range && field.text.toString() == target.source) editor.apply(change)
            }
        }
    }
    if (enabled) Commands(vault) {
        bind(KEYCODE_E, TextKey.DONE) { perform(TextKey.SAVE) }
        if (!finding) {
            if (editor.canUndo) bind(KEYCODE_Z, TextKey.UNDO) { perform(TextKey.UNDO) }
            if (editor.canRedo) bind(KEYCODE_Z, TextKey.REDO, META_CTRL_ON or META_SHIFT_ON) { perform(TextKey.REDO) }
        }
        if (!editor.markdown) return@Commands
        bind(KEYCODE_F, TextKey.FIND_IN_NOTE) { perform(TextKey.FIND_IN_NOTE) }
        if (!finding) {
            bind(KEYCODE_B, TextKey.BOLD) { perform(TextKey.BOLD) }
            bind(KEYCODE_I, TextKey.ITALIC) { perform(TextKey.ITALIC) }
            bind(KEYCODE_K, TextKey.LINK) { perform(TextKey.LINK) }
            bind(KEYCODE_RIGHT_BRACKET, TextKey.INDENT) { perform(TextKey.INDENT) }
            bind(KEYCODE_LEFT_BRACKET, TextKey.OUTDENT) { perform(TextKey.OUTDENT) }
        }
    }
    if (finding) {
        FindText(field) { finding = false; focus.requestFocus() }
    } else if (enabled && !commands?.links.isNullOrEmpty()) {
        LazyColumn(Modifier.fillMaxWidth().heightIn(max = Tokens.rowAndroid * 3)) {
            items(commands?.links.orEmpty(), key = { it.path }) { item ->
                ListItem(onClick = { perform(TextKey.LINK, item) },
                    supportingContent = { item.detail?.let { Text(it) } }) { Text(item.label) }
            }
        }
    }
    val scroll = rememberScrollState()
    val threshold = with(LocalDensity.current) { Tokens.rowAndroid.toPx() * 3 }
    // A flick traverses the short strip even with Aa and Save pinned on a narrow phone.
    val fling = remember(scroll, threshold) {
        object : FlingBehavior {
            override suspend fun ScrollScope.performFling(initialVelocity: Float): Float {
                if (kotlin.math.abs(initialVelocity) < threshold) return initialVelocity
                val end = if (initialVelocity > 0) scroll.maxValue else 0
                animate(scroll.value.toFloat(), end.toFloat()) { value, _ -> scrollBy(value - scroll.value) }
                return 0f
            }
        }
    }
    val surface = rgba(colors().surface)
    Row(Modifier.fillMaxWidth().reserveDrag(vault).background(surface).padding(vertical = Tokens.space2),
        verticalAlignment = Alignment.CenterVertically) {
        @Composable fun command(key: TextKey, icon: String? = null, selected: Boolean = false, possible: Boolean = true) {
            val usable = possible && (enabled || key == TextKey.SAVE && !vault.busy)
            val tint = rgba(if (selected) colors().accent else colors().text).copy(
                alpha = if (usable) 1f else Tokens.opacityDisabled)
            IconButton({ perform(key) }, Modifier.size(Tokens.rowAndroid).named(key)
                .focusProperties { canFocus = false }.semantics { this.selected = selected }
                .background(if (selected) rgba(colors().selection) else Color.Transparent)
                .then(if (selected) Modifier.border(Tokens.focusWidth, tint) else Modifier),
                enabled = usable) {
                if (key == TextKey.INDENT || key == TextKey.OUTDENT) FormatIcon(key, tint)
                else if (icon != null) Box(if (key == TextKey.REDO) Modifier.scale(-1f, 1f) else Modifier) {
                    Pixel(icon, tint = tint)
                } else {
                    val italic = key == TextKey.ITALIC
                    val label = when (key) {
                        TextKey.FORMAT -> "Aa"
                        TextKey.BOLD -> "B"
                        TextKey.ITALIC -> "I"
                        TextKey.COLON -> ":"
                        TextKey.DASH -> "-"
                        else -> "H"
                    }
                    Text(label, color = tint, style = LocalFonts.current.body(bold = !italic),
                        fontStyle = if (italic) FontStyle.Italic else FontStyle.Normal)
                }
            }
        }
        command(TextKey.UNDO, "undo", possible = editor.canUndo)
        command(TextKey.REDO, "undo", possible = editor.canRedo)
        Row(Modifier.weight(1f).drawWithContent {
            drawContent()
            val fade = Tokens.space8.toPx()
            fun shade(x: Float, left: Boolean) {
                val colors = listOf(surface, surface.copy(alpha = .92f), surface.copy(alpha = 0f))
                drawRect(Brush.horizontalGradient(if (left) colors else colors.reversed(), x, x + fade),
                    Offset(x, 0f), Size(fade, size.height))
            }
            if (scroll.canScrollForward) shade(size.width - fade, false)
            if (scroll.canScrollBackward) shade(0f, true)
        }.horizontalScroll(scroll, flingBehavior = fling), horizontalArrangement = Arrangement.Center) {
            if (editor.markdown) {
                command(TextKey.BOLD, selected = active?.bold == true)
                command(TextKey.ITALIC, selected = active?.italic == true)
                command(TextKey.LINK, "link", active?.link == true)
                if (list != null) {
                    command(TextKey.INDENT, null, possible = list.canIndent)
                    command(TextKey.OUTDENT, null, possible = list.canOutdent)
                } else {
                    command(TextKey.HEADING, selected = active?.heading == true)
                }
                command(TextKey.ADD_TASK, "todo", active?.task == true || commands?.actions?.contains(NoteAction.TASK) == true)
            } else {
                command(TextKey.COLON)
                command(TextKey.DASH)
                command(TextKey.OUTDENT, null)
                command(TextKey.INDENT, null)
            }
            command(TextKey.FIND_IN_NOTE, "search")
        }
        if (editor.markdown) {
            if (panel) command(TextKey.SHOW_KEYBOARD, "shortcuts", selected = true)
            else command(TextKey.FORMAT)
        }
        IconButton({ perform(TextKey.SAVE) }, Modifier.size(Tokens.rowAndroid).named(TextKey.SAVE)
            .focusProperties { canFocus = false }, enabled = !vault.busy) {
            Pixel("check", tint = rgba(colors().accent))
        }
    }
    if (editor.markdown) KeyboardReplacement(panel, { showPanel(false) }) {
        FormatPanel(commands?.actions.orEmpty(), list, enabled) { key, action -> perform(key, action = action) }
    }
}

@Composable
private fun FindText(field: TextFieldState, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    val source = field.text.toString()
    val matches = remember(source, query) {
        if (query.isEmpty()) emptyList() else buildList {
            var i = source.indexOf(query, ignoreCase = true)
            while (i >= 0) {
                add(TextRange(i, i + query.length))
                i = source.indexOf(query, i + query.length, true)
            }
        }
    }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    fun show(delta: Int) {
        if (matches.isEmpty()) return
        val index = matches.indexOf(field.selection)
        val next = if (index >= 0) (index + delta).mod(matches.size)
            else matches.indexOfFirst { it.start >= field.selection.min }.coerceAtLeast(0)
        field.edit { selection = matches[next] }
    }
    LaunchedEffect(matches) { show(0) }
    BackHandler(onBack = close)
    Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.space2), verticalAlignment = Alignment.CenterVertically) {
        OutlinedTextField(query, { query = it }, Modifier.weight(1f).named(TextKey.FIND_IN_NOTE).focusRequester(focus),
            singleLine = true, shape = RectangleShape, keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { show(1) }))
        val count = "${matches.indexOf(field.selection) + 1}/${matches.size}"
        Text(count, Modifier.padding(horizontal = Tokens.space1))
        Tool(TextKey.BACK, "arrow-up", matches.isNotEmpty()) { show(-1) }
        Tool(TextKey.FORWARD, "arrow-down", matches.isNotEmpty()) { show(1) }
        Tool(TextKey.CLOSE, "close", action = close)
    }
}

private class WritingKeyboard(private val view: View) {
    private var active: WritingConnection? = null

    fun connect(input: InputConnection, vault: Vault) = WritingConnection(input, vault).also { active = it }

    fun finishWord(field: TextFieldState) {
        val connection = active ?: return
        if (field.composition == null && !connection.batching) return
        connection.finishWord(view)
        active = null
        view.context.getSystemService(InputMethodManager::class.java).restartInput(view)
    }
}

private class WritingConnection(input: InputConnection, private val vault: Vault) : InputConnectionWrapper(input, true) {
    private var depth = 0
    val batching get() = depth > 0

    fun finishWord(view: View) {
        finishComposingText()
        while (depth > 0) endBatchEdit()
        // Compose still accepts commits after closeConnection. Detach this batch so
        // a late IME commit cannot replace the selection created by the command.
        super.closeConnection()
        setTarget(BaseInputConnection(view, true))
    }

    override fun beginBatchEdit(): Boolean {
        depth++
        return super.beginBatchEdit()
    }

    override fun endBatchEdit(): Boolean {
        if (depth > 0) depth--
        return super.endBatchEdit()
    }

    override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
        // Finish Return before the first composing letters of the body in the same batch.
        val split = vault.naming && text?.toString() == "\n"
        val result = super.commitText(text, newCursorPosition)
        if (split) {
            repeat(depth) { super.endBatchEdit() }
            repeat(depth) { super.beginBatchEdit() }
        }
        return result
    }
}

@OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
@Composable
internal fun WritingPage(
    vault: Vault, editor: Editor, focus: FocusRequester, model: ReaderModel?, blocks: List<NoteBlock>, position: Passage,
) {
    val scroll = rememberScrollState()
    val field = editor.field
    val naming = vault.naming
    val view = LocalView.current
    var panel by remember(editor) { mutableStateOf(false) }
    val session = remember(view, editor) { WritingKeyboard(view) }
    val input = remember(editor) {
        InputTransformation {
            if (!vault.naming) with(editor.input) { transformInput() }
            else {
                val value = asCharSequence().toString()
                val newline = value.indexOf('\n')
                if (newline < 0) vault.changeInput(value)
                else {
                    // Return and the first composing letters can arrive in one IME batch.
                    val end = (0 until changes.changeCount).map { changes.getRange(it) }
                        .firstOrNull { newline in it }?.end ?: newline + 1
                    if (value != "\n") vault.changeInput(value.removeRange(newline, end))
                    vault.enterTitle(fromKeyboard = true)
                    if (vault.naming) revertAllChanges() else {
                        if (end < length) replace(end, length, "")
                        replace(0, newline + 1, "")
                        val retained = vault.draft?.value.orEmpty()
                        if (retained.isNotEmpty()) replace(0, 0, retained)
                        if (length > 0) vault.changeInput(asCharSequence().toString())
                    }
                }
            }
        }
    }
    val style = if (naming) LocalFonts.current.title(serif = LocalFonts.current.serifTitle).copy(color = rgba(colors().text))
        else LocalFonts.current.body(role = if (editor.markdown) TextKey.READING else TextKey.CODE).copy(color = rgba(colors().text))
    var layout by remember(editor) { mutableStateOf<TextLayoutResult?>(null) }
    val keyboard = LocalSoftwareKeyboardController.current
    val margin = Tokens.space4 + Tokens.space1
    val density = LocalDensity.current
    val selection = field.selection
    val source = field.text.toString()
    // Replacing the transformation restarts the IME, even when only the styles changed.
    val styled by rememberUpdatedState(if (naming) null else styledSource(source, model, !editor.markdown))
    val transform = remember(editor) {
        OutputTransformation { styled?.let { with(it) { transformOutput() } } }
    }
    var placed by remember(editor) { mutableStateOf(position.entry == null) }
    var top by remember(editor) { mutableIntStateOf(0) }
    LaunchedEffect(layout, placed, selection, blocks, top) {
        val result = layout ?: return@LaunchedEffect
        if (placed && result.layoutInput.text.text == source) {
            snapshotFlow { scroll.value to scroll.viewportSize }.collect { (offset, height) ->
                position.track(result, selection.end, offset - top, height, blocks)
            }
        }
    }
    val reserve = with(density) { (Tokens.rowAndroid + Tokens.space4).toPx() }
    LaunchedEffect(layout, selection, scroll.viewportSize) {
        val result = layout ?: return@LaunchedEffect
        if (result.layoutInput.text.text != source || scroll.viewportSize == 0) return@LaunchedEffect
        val caret = result.getCursorRect(selection.end)
        if (!placed) {
            val anchor = position.entry ?: return@LaunchedEffect
            val y = if (anchor.baseline) result.getLineBaseline(result.getLineForOffset(selection.end)) else caret.top
            val difference = y.roundToInt() - anchor.y
            top = maxOf(0, -difference)
            scroll.scrollTo(maxOf(0, difference))
            placed = true
            return@LaunchedEffect
        }
        val room = if (selection.collapsed) caret.height else maxOf(reserve, caret.height)
        val lower = (top + caret.bottom + room - scroll.viewportSize).roundToInt()
        val upper = top + caret.top.roundToInt()
        val target = scroll.value.coerceIn(minOf(upper, lower), upper)
        if (target != scroll.value) scroll.scrollTo(target)
    }
    Column(Modifier.fillMaxSize()) {
        if (!editor.markdown) Definition(vault, source)
        val returnToText = if (!panel) Modifier else Modifier.pointerInput(editor) {
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                panel = false
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f).then(returnToText)) {
            val viewport = maxHeight
            val height = with(density) { ((layout?.size?.height ?: 0) + top).toDp() }
            val space = if (height > viewport) maxOf(viewport * .45f, Tokens.rowAndroid + with(density) {
                style.lineHeight.toDp()
            }) else viewport - height
            Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(horizontal = margin)) {
                if (top > 0) Spacer(Modifier.height(with(density) { top.toDp() }))
                InterceptPlatformTextInput({ request, next ->
                    next.startInputMethod { info ->
                        session.connect(request.createInputConnection(info), vault)
                    }
                }) {
                    BasicTextField(field, Modifier.fillMaxWidth().focusRequester(focus)
                        .then(if (naming) Modifier.named(TextKey.TITLE) else Modifier),
                        inputTransformation = input, readOnly = !vault.canEdit || (vault.busy && !vault.rereading),
                        outputTransformation = transform, cursorBrush = androidx.compose.ui.graphics.SolidColor(rgba(colors().textLink)),
                        onTextLayout = { layout = it() }, textStyle = style)
                }
                Spacer(Modifier.fillMaxWidth().height(space).pointerInput(editor) {
                    detectTapGestures {
                        if (!vault.busy && vault.canEdit) {
                            field.edit { this.selection = TextRange(length) }
                            focus.requestFocus()
                            keyboard?.show()
                        }
                    }
                })
            }
        }
        if (naming) {
            IconButton({ vault.enterTitle() }, Modifier.align(Alignment.End).named(TextKey.DONE), enabled = !vault.busy) {
                Pixel("check", tint = rgba(colors().accent))
            }
        } else {
            editor.titleWarning.value?.let { reason ->
                Snackbar(dismissAction = { Tool(TextKey.CLOSE, "close") { editor.titleWarning.value = null } }) {
                    Text(reason)
                }
            }
            WritingBar(vault, editor, focus, session, panel) { panel = it }
        }
    }
}

internal fun indentYaml(source: String, range: TextRange, remove: Boolean): EditorChange {
    val result = StringBuilder(source)
    var first = range.min
    var last = range.max
    var line = source.lastIndexOf('\n', maxOf(first, last - 1) - 1) + 1
    while (true) {
        val count = if (remove) {
            val spaces = when {
                source.startsWith("  ", line) -> 2
                source.startsWith(" ", line) || source.startsWith("\t", line) -> 1
                else -> 0
            }
            result.delete(line, line + spaces)
            -spaces
        } else {
            result.insert(line, "  ")
            2
        }
        if (first >= line) first = maxOf(line, first + count)
        last = maxOf(line, last + count)
        if (line <= range.min) break
        line = source.lastIndexOf('\n', line - 2) + 1
    }
    return EditorChange(result.toString(), first.toUInt(), last.toUInt())
}

@Composable
private fun ColumnScope.Definition(vault: Vault, source: String) {
    val file = vault.current ?: return
    var preview by remember { mutableStateOf(false) }
    var checked by remember { mutableStateOf(source) }
    var issue by remember { mutableStateOf<BaseIssue?>(null) }
    var status by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(source, vault.catalog, vault.generation) {
        kotlinx.coroutines.delay(180)
        issue = withContext(Dispatchers.Default) { validateBase(source) }
        checked = source
        status = null
        if (issue != null) return@LaunchedEffect
        val request = vault.catalog?.graphView(source, null) ?: return@LaunchedEffect
        try {
            while (request.state() == BaseState.LOADING) kotlinx.coroutines.delay(25)
            val info = request.info()
            if (info != null) status = request.views().getOrNull(info.selected.toInt())?.let {
                it.name + " · " + showingText(info.count.toULong(), info.total)
            } else issue = request.issue()
        } finally { request.cancel() }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.space3), verticalAlignment = Alignment.CenterVertically) {
        Text(file.title, Modifier.weight(1f), style = LocalFonts.current.body(16, bold = true),
            maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        Tool(if (preview) TextKey.CLOSE else TextKey.VIEWS, if (preview) "close" else "eye") { preview = !preview }
    }
    if (!preview) status?.let {
        Text(it, Modifier.fillMaxWidth().padding(horizontal = Tokens.space3), style = LocalFonts.current.body(14), maxLines = 3)
    }
    if (preview) {
        Box(Modifier.fillMaxWidth().weight(.85f)) { BasePage(vault, file, checked) }
        HorizontalDivider()
    } else issue?.let {
        Text(it.description(), Modifier.fillMaxWidth().heightIn(max = Tokens.rowAndroid * 2)
            .background(MaterialTheme.colorScheme.errorContainer).verticalScroll(rememberScrollState()).padding(Tokens.space2),
            color = MaterialTheme.colorScheme.onErrorContainer, style = LocalFonts.current.body(14))
    }
}
