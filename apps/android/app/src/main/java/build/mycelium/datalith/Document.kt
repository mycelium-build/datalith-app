package build.mycelium.datalith

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.background
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.draw.scale
import androidx.compose.foundation.text.input.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun Document(vault: Vault) {
    val file = vault.current
    val isList = file?.icon == "todo"
    val offset = vault.positions[file?.path]
    val state = rememberLazyListState(offset?.first ?: 0, offset?.second ?: 0)
    DisposableEffect(file?.path) {
        onDispose {
            if (file != null) vault.positions[file.path] = state.firstVisibleItemIndex to state.firstVisibleItemScrollOffset
        }
    }
    val behavior = FloatingToolbarDefaults.exitAlwaysScrollBehavior(FloatingToolbarExitDirection.Bottom)
    val options = remember { TaskOptions() }
    val fonts = LocalFonts.current
    val source = vault.source
    val editor = vault.editor
    val reading = produceState<Reading?>(null, source, editor) {
        if (file?.icon == "note" && editor == null) value = withContext(Dispatchers.Default) { readNote(source) }
    }.value
    val context = LocalContext.current
    var reveal by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val list = key(source) { produceState<TaskList?>(null, source, options.filter, options.letter, options.sort,
        options.reverse, options.query) {
        if (isList) value = withContext(Dispatchers.Default) { options.list(source) }
    }.value }
    if (vault.naming && file != null) {
        NewNoteTitle(vault, file)
        return
    }
    BackHandler(enabled = vault.editing && !vault.showFiles) { vault.finishEditing() }
    vault.draft?.takeIf { it.input == Input.TASK }?.let { TaskSheet(vault, it) }
    BackHandler(enabled = !vault.showFiles && !vault.adding && !vault.searching && options.search) {
        options.search = false
        options.query = ""
    }
    LaunchedEffect(reveal, list?.rows?.size) {
        if (reveal && list != null) {
            state.scrollToItem(list.rows.size + 1)
            reveal = false
        }
    }
    if (vault.searching) {
        Search(vault) { vault.searching = false }
        return
    }
    val hit = vault.passage
    val highlighted = remember(hit, reading, list) {
        if (list == null && reading == null) null else hit?.let { passageIndex(it, vault.query, reading, list) }
    }
    LaunchedEffect(hit, highlighted) {
        if (highlighted != null) {
            state.scrollToItem(highlighted)
            kotlinx.coroutines.delay(1800)
            vault.passage = null
        }
    }
    val scroll = if (isList || vault.editing) null else behavior
    val margin = Tokens.space4 + Tokens.space1
    val inset = Tokens.space12 * 2
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding()
        .then(if (scroll != null) Modifier.nestedScroll(scroll) else Modifier)) {
        if (editor != null) {
            val focus = remember { FocusRequester() }
            Column(Modifier.fillMaxSize()) {
                BasicTextField(editor.field, Modifier.fillMaxWidth().weight(1f)
                    .padding(horizontal = margin).focusRequester(focus),
                    inputTransformation = editor.input, readOnly = vault.busy, textStyle = fonts.body(role = TextKey.READING).copy(color = rgba(colors().text)))
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Tool(TextKey.UNDO, "undo", editor.canUndo && !vault.busy, editor::undo)
                    Box(Modifier.scale(-1f, 1f)) { Tool(TextKey.REDO, "undo", editor.canRedo && !vault.busy, editor::redo) }
                    Spacer(Modifier.weight(1f))
                    IconButton(vault::finishEditing, Modifier.named(TextKey.SAVE), enabled = !vault.busy) {
                        Pixel("check", tint = rgba(colors().accent))
                    }
                }
            }
            LaunchedEffect(editor) { focus.requestFocus() }
            return@Box
        } else {
            LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(top = Tokens.space6, bottom = inset)) {
                item {
                    Title(file?.title ?: text(when (vault.indexState) {
                        IndexState.LOADING -> TextKey.LOADING
                        IndexState.ERROR -> TextKey.UNAVAILABLE
                        IndexState.EMPTY -> TextKey.EMPTY_VAULT
                        else -> TextKey.CHOOSE
                    }),
                        Modifier.passage(highlighted == 0).padding(horizontal = margin, vertical = Tokens.space2).semantics {
                            customActions = listOf(CustomAccessibilityAction(text(TextKey.OPEN_DRAWER)) {
                                vault.showFiles = true
                                true
                            })
                        },
                        serif = file != null && fonts.serifTitle)
                }
                when {
                    list != null -> checklist(vault, source, options, list, highlighted)
                    reading != null -> note(vault, reading, highlighted)
                    file?.icon == "base" -> item { Text(vault.source, Modifier.padding(margin), style = fonts.body(role = TextKey.CODE)) }
                }
            }
        }
        val bottom = Modifier.align(Alignment.BottomCenter)
        if (vault.adding) {
            TaskInput(vault, bottom) { options.reset(); reveal = true }
        } else {
            val actions: @Composable RowScope.() -> Unit = {
                    History(vault, -1)
                    History(vault, 1)
                    Tool(TextKey.SEARCH, "search") { vault.searching = true }
                    if (isList) {
                        TaskMenus(options) { scope.launch { state.scrollToItem(0) } }
                    } else if (file != null) {
                        Tool(TextKey.SHARE, "download") {
                            vault.share(context, file)
                        }
                    }
            }
            val padding = PaddingValues(horizontal = Tokens.space2)
            if (vault.readOnly || file == null) {
                HorizontalFloatingToolbar(true, modifier = bottom.padding(bottom = Tokens.space4),
                    contentPadding = padding, scrollBehavior = scroll, content = actions)
            } else {
                val primary = if (isList) TextKey.ADD else TextKey.EDIT
                HorizontalFloatingToolbar(true, modifier = bottom, contentPadding = padding,
                    scrollBehavior = scroll, content = actions, floatingActionButton = {
                        FloatingActionButton(modifier = Modifier.named(primary),
                            containerColor = rgba(colors().accent), contentColor = rgba(colors().textOnAccent),
                            onClick = {
                                if (isList) vault.beginTask()
                                else {
                                    val headers = if (reading?.properties.isNullOrEmpty()) 1 else 2
                                    val index = state.firstVisibleItemIndex - headers
                                    val run = reading?.paragraphs?.getOrNull(index)?.runs?.firstOrNull()
                                    vault.beginEditing(run?.let { source.indexOf(it.value) } ?: 0)
                                }
                            }) { Pixel(if (isList) "plus" else "pen") }
                    })
            }
        }
    }
}

@Composable
fun Tool(key: TextKey, icon: String, enabled: Boolean = true, action: () -> Unit) {
    IconButton(action, Modifier.named(key).size(Tokens.rowAndroid), enabled = enabled) {
        Box(if (key == TextKey.SHARE) Modifier.rotate(180f) else Modifier) { Pixel(icon) }
    }
}

@Composable
fun Modifier.passage(active: Boolean) = if (active) background(rgba(colors().selection)) else this

@Composable
private fun NewNoteTitle(vault: Vault, file: Entry) {
    val value = requireNotNull(vault.draft).value
    val name = remember { TextFieldState(value, TextRange(0, value.length)) }
    val focus = remember { FocusRequester() }
    BackHandler { if (!vault.busy) vault.enterTitle() }
    Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding().padding(Tokens.space4)) {
        BasicTextField(name, Modifier.fillMaxWidth().named(TextKey.TITLE).focusRequester(focus),
            lineLimits = TextFieldLineLimits.SingleLine, readOnly = vault.busy,
            inputTransformation = InputTransformation { vault.changeInput(asCharSequence().toString()) },
            textStyle = LocalFonts.current.title(serif = LocalFonts.current.serifTitle).copy(color = rgba(colors().text)),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next), onKeyboardAction = { vault.enterTitle() })
        Spacer(Modifier.weight(1f))
        IconButton(vault::enterTitle, Modifier.align(Alignment.End).named(TextKey.DONE), enabled = !vault.busy) {
            Pixel("check", tint = rgba(colors().accent))
        }
    }
    LaunchedEffect(file.path) { focus.requestFocus() }
}

@Composable
private fun History(vault: Vault, direction: Int) {
    val past = direction < 0
    val stack = if (past) vault.back else vault.forward
    val enabled = stack.isNotEmpty() && !vault.busy
    val label = if (past) TextKey.BACK else TextKey.FORWARD
    var menu by remember { mutableStateOf(false) }
    Box {
        Box(Modifier.size(Tokens.rowAndroid).named(label).combinedClickable(
            enabled = enabled, role = Role.Button, onLongClickLabel = text(TextKey.HISTORY),
            onLongClick = { menu = true }, onClick = { if (past) vault.previous() else vault.next() }),
            contentAlignment = Alignment.Center) {
            Pixel(if (past) "arrow-left" else "arrow-right",
                tint = rgba(colors().text).copy(alpha = if (enabled) 1f else Tokens.opacityDisabled))
        }
        DropdownMenu(menu, { menu = false }) {
            stack.asReversed().take(10).forEachIndexed { index, item ->
                DropdownMenuItem({ Text(item.title) }, { menu = false; vault.select(item, direction * (index + 1)) },
                    leadingIcon = { Pixel(item.icon) })
            }
        }
    }
}
