package build.mycelium.datalith

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.input.TextFieldLineLimits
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
import androidx.compose.foundation.text.input.TextFieldState
import build.mycelium.datalith.core.*
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun Document(vault: Vault) {
    val file = vault.current
    val isList = file?.icon == "todo"
    val state = rememberLazyListState()
    val behavior = FloatingToolbarDefaults.exitAlwaysScrollBehavior(FloatingToolbarExitDirection.Bottom)
    val options = remember { TaskOptions() }
    val fonts = LocalFonts.current
    val source = vault.source
    val reading = produceState<Reading?>(null, source) {
        if (file?.icon == "note") value = withContext(Dispatchers.Default) { readNote(source) }
    }.value
    val context = LocalContext.current
    var reveal by remember { mutableStateOf(false) }
    var draft by remember { mutableStateOf(TextFieldState()) }
    val scope = rememberCoroutineScope()
    val list = produceState<TaskList?>(null, source, options.filter, options.letter, options.sort,
        options.reverse, options.query) {
        if (isList) value = withContext(Dispatchers.Default) { options.list(source) }
    }.value
    if (vault.naming && file != null) {
        NewNoteTitle(vault, file)
        return
    }
    val cancelEdit = confirmDiscard({ draft.text.toString() != vault.source }) { vault.editing = false }
    BackHandler(enabled = vault.editing) { if (!vault.busy) cancelEdit() }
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
        if (vault.editing) {
            val focus = remember { FocusRequester() }
            BasicTextField(draft, Modifier.fillMaxSize().padding(horizontal = margin)
                .padding(bottom = inset).focusRequester(focus),
                readOnly = vault.busy, textStyle = fonts.body(role = TextKey.CODE).copy(color = rgba(colors().text)))
            LaunchedEffect(Unit) { focus.requestFocus() }
        } else {
            LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(top = Tokens.space6, bottom = inset)) {
                item {
                    Title(file?.title ?: text(TextKey.CHOOSE),
                        Modifier.passage(highlighted == 0).padding(horizontal = margin, vertical = Tokens.space2).semantics {
                            customActions = listOf(CustomAccessibilityAction(text(TextKey.OPEN_DRAWER)) {
                                vault.showFiles = true
                                true
                            })
                        },
                        serif = file != null && fonts.serifTitle)
                }
                when {
                    list != null -> checklist(vault, options, list, highlighted)
                    reading != null -> note(vault, reading, highlighted)
                    file?.icon == "base" -> item { Text(vault.source, Modifier.padding(margin), style = fonts.body(role = TextKey.CODE)) }
                }
            }
        }
        val bottom = Modifier.align(Alignment.BottomCenter)
        if (vault.adding) {
            TaskInput(bottom, close = { vault.adding = false }) { value, clear ->
                vault.save(addTask(vault.source, value)) {
                    clear()
                    options.reset()
                    reveal = true
                }
            }
        } else {
            val actions: @Composable RowScope.() -> Unit = {
                if (vault.editing) {
                    Tool(TextKey.CANCEL, "close", !vault.busy, cancelEdit)
                    Spacer(Modifier.width(Tokens.rowAndroid * 3))
                } else {
                    Tool(TextKey.BACK, "arrow-left", vault.hasHistory, vault::previous)
                    Tool(TextKey.FORWARD, "arrow-right", vault.forward.isNotEmpty(), vault::next)
                    Tool(TextKey.SEARCH, "search") { vault.searching = true }
                    if (isList) {
                        TaskMenus(options) { scope.launch { state.scrollToItem(0) } }
                    } else if (file != null) {
                        Tool(TextKey.SHARE, "download") {
                            vault.share(context, file)
                        }
                    }
                }
            }
            val padding = PaddingValues(horizontal = Tokens.space2)
            if (vault.readOnly || file == null) {
                HorizontalFloatingToolbar(true, modifier = bottom.padding(bottom = Tokens.space4),
                    contentPadding = padding, scrollBehavior = scroll, content = actions)
            } else {
                val primary = when {
                    isList -> TextKey.ADD
                    vault.editing -> TextKey.SAVE
                    else -> TextKey.EDIT
                }
                HorizontalFloatingToolbar(true, modifier = bottom, contentPadding = padding,
                    scrollBehavior = scroll, content = actions, floatingActionButton = {
                        FloatingActionButton(modifier = Modifier.named(primary),
                            containerColor = rgba(if (vault.editing) colors().surfaceSunken else colors().accent),
                            contentColor = rgba(if (vault.editing) colors().text else colors().textOnAccent),
                            onClick = {
                                when {
                                    isList -> vault.adding = true
                                    vault.editing -> vault.save(draft.text.toString())
                                    else -> {
                                        val headers = if (reading?.properties.isNullOrEmpty()) 1 else 2
                                        val index = state.firstVisibleItemIndex - headers
                                        val run = reading?.paragraphs?.getOrNull(index)?.runs?.firstOrNull()
                                        val anchor = run?.let { vault.source.indexOf(it.value) } ?: 0
                                        draft = TextFieldState(vault.source, TextRange(anchor.coerceAtLeast(0)))
                                        vault.editing = true
                                    }
                                }
                            }) { Pixel(if (isList) "plus" else if (vault.editing) "check" else "pen") }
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
    val name = remember { TextFieldState(file.title, TextRange(0, file.title.length)) }
    val focus = remember { FocusRequester() }
    fun enter() {
        if (name.text.toString() == file.title) vault.naming = false
        else if (validName(name.text.toString())) vault.relocate(file, name.text.toString())
        else vault.error = text(TextKey.UNAVAILABLE)
    }
    BackHandler { if (!vault.busy) enter() }
    Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding().padding(Tokens.space4)) {
        BasicTextField(name, Modifier.fillMaxWidth().named(TextKey.TITLE).focusRequester(focus),
            lineLimits = TextFieldLineLimits.SingleLine, readOnly = vault.busy,
            textStyle = LocalFonts.current.title(serif = LocalFonts.current.serifTitle).copy(color = rgba(colors().text)),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next), onKeyboardAction = { enter() })
        Spacer(Modifier.weight(1f))
        Box(Modifier.align(Alignment.End)) { Tool(TextKey.DONE, "check", !vault.busy, ::enter) }
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}
