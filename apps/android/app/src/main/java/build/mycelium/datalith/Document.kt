package build.mycelium.datalith

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.background
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.text.input.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun Document(vault: Vault) {
    val file = vault.current
    var board by remember { mutableStateOf<BaseRows?>(null) }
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
    LaunchedEffect(source) {
        if (options.deletion?.source != source) options.deletion = null
    }
    val editor = vault.editor
    val position = remember(file?.path) { Passage() }
    val raw = editor?.field?.text?.toString() ?: source
    val model = sourceModel(vault, raw)
    val blocks = remember(model) { model?.bodyBlocks().orEmpty() }
    val blockPadding = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.space2.roundToPx() }
    val images = remember(file?.path) { Images() }
    val rows = remember(model) { model?.rows().orEmpty() }
    val reading = key(source) { produceState<Reading?>(null, editor, vault.passage, vault.catalog) {
        if (file?.icon == "note" && editor == null && (vault.catalog == null || vault.passage != null)) {
            value = withContext(Dispatchers.Default) { readNote(source) }
        }
    }.value }
    val headers = if (model?.hasProperties == true || !reading?.properties.isNullOrEmpty()) 2 else 1
    LaunchedEffect(editor, model, reading) {
        if (editor == null && model != null && position.entry != null) {
            withFrameNanos { }
            position.leave(state, blocks, headers, blockPadding)
        }
    }
    val context = LocalContext.current
    var reveal by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val list = key(source) { produceState<TaskList?>(null, source, options.filter, options.letter, options.sort,
        options.reverse, options.query, options.collapsed.toList()) {
        if (isList) value = withContext(Dispatchers.Default) { options.list(source) }
    }.value }
    if (vault.naming && file != null) {
        NewNoteTitle(vault, file)
        return
    }
    BackHandler(enabled = vault.editing && !vault.showFiles && !vault.showOutline) { vault.finishEditing() }
    vault.draft?.takeIf { it.input == Input.TASK || it.input == Input.SUBTASK }?.let { TaskSheet(vault, it, options) }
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
    var destination by remember { mutableStateOf<NoteHeading?>(null) }
    val highlighted = remember(hit, reading, list, model) {
        if (list == null && reading == null) null else hit?.let {
            val index = passageIndex(it, vault.query, reading, list)
            if (model == null || index < headers) index else model.readerIndex(index - headers) + headers
        }
    }
    LaunchedEffect(hit, highlighted) {
        if (highlighted != null) {
            state.scrollToItem(highlighted)
            kotlinx.coroutines.delay(1800)
            vault.passage = null
        }
    }
    val readingPage = !isList && !vault.editing && vault.cell == null
    val atEnd = !state.canScrollForward
    LaunchedEffect(atEnd) { if (atEnd) behavior.state.offset = 0f }
    val scroll = if (readingPage && !atEnd) behavior else null
    val margin = Tokens.space4 + Tokens.space1
    var height by remember { mutableIntStateOf(0) }
    val overflow by remember(state) { derivedStateOf {
        val info = state.layoutInfo
        state.firstVisibleItemIndex > 0 || info.totalItemsCount > info.visibleItemsInfo.size ||
            (info.visibleItemsInfo.lastOrNull()?.let { it.offset + it.size } ?: 0) > info.viewportEndOffset
    } }
    val inset = with(androidx.compose.ui.platform.LocalDensity.current) {
        if (isList || !overflow) Tokens.space12 * 2 else maxOf(Tokens.space12 * 2, height.toDp() * .45f)
    }
    // Material computes the exit distance from the toolbar's parent. Include the
    // bottom system inset in that parent and pad the toolbar itself instead.
    val safe = WindowInsets.safeDrawing
    val pageInsets = if (readingPage) safe.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal) else safe
    val sections = model?.headings.orEmpty()
    val anchor by remember(state, editor, blocks, headers) { derivedStateOf {
        if (editor != null) editor.field.selection.start.toUInt()
        else if (!state.canScrollBackward) blocks.firstOrNull()?.sourceStart ?: 0u
        else {
            val middle = state.layoutInfo.viewportStartOffset + state.layoutInfo.viewportSize.height / 3
            val row = state.layoutInfo.visibleItemsInfo.lastOrNull { it.offset <= middle }?.index ?: 0
            blocks.getOrNull(row - headers)?.sourceStart ?: 0u
        }
    } }
    val active = remember(sections, destination, anchor) {
        if (sections.isEmpty()) -1 else currentHeading(sections, destination?.position ?: anchor)?.toInt() ?: -1
    }
    val jumpIndex = remember(destination, blocks, headers) {
        destination?.let { heading ->
            blocks.indexOfFirst { it.sourceStart == heading.position && it.content is BlockContent.Heading }
                .takeIf { it >= 0 }?.plus(headers)
        }
    }
    LaunchedEffect(destination) {
        val section = destination ?: return@LaunchedEffect
        if (editor != null) editor.field.edit { selection = TextRange(section.position.toInt().coerceIn(0, length)) }
        else if (jumpIndex != null) state.scrollToItem(jumpIndex, -state.layoutInfo.viewportSize.height / 3)
        kotlinx.coroutines.delay(1800)
        destination = null
    }
    Outline(vault, sections, active, jump = { destination = it }) { permanent ->
        val menu = sections.size >= 2 && !permanent
        Box(Modifier.fillMaxSize().windowInsetsPadding(pageInsets).imePadding()
            .then(if (scroll != null) Modifier.nestedScroll(scroll) else Modifier)) {
            if (file?.icon == "base" && editor == null) {
                BasePage(vault, file) { board = it }
            } else if (file?.icon == "image") {
                val scrollImage = androidx.compose.foundation.rememberScrollState()
                Box(Modifier.fillMaxSize().padding(bottom = Tokens.rowAndroid * 2)
                    .verticalScroll(scrollImage), contentAlignment = Alignment.Center) {
                    Media(vault, remember(file.path, vault.generation) { Images() }, Destination.Local(file.path), file.title)
                }
            } else if (editor != null) {
                val focus = remember { FocusRequester() }
                WritingPage(vault, editor, focus, model, blocks, position)
                LaunchedEffect(editor) {
                    focus.requestFocus()
                    snapshotFlow { editor.field.text.toString() }.collect { editor.sync() }
                }
                return@Box
            } else if (file?.icon != "note" || model != null || reading != null) {
                val tap = if (model != null && vault.canEdit) remember(file?.path, source) {
                    ReadingTap(vault, state, position, source)
                } else null
                LazyColumn(Modifier.fillMaxSize().then(tap?.belowText ?: Modifier).onSizeChanged { height = it.height }, state = state, contentPadding = PaddingValues(top = Tokens.space6, bottom = inset)) {
                    item {
                        Title(file?.title ?: text(when (vault.indexState) {
                            IndexState.LOADING -> TextKey.LOADING
                            IndexState.ERROR -> TextKey.UNAVAILABLE
                            IndexState.EMPTY -> TextKey.EMPTY_VAULT
                            else -> TextKey.CHOOSE
                        }),
                            Modifier.passage(highlighted == 0).fillMaxWidth().semantics {
                                if (menu) customActions = listOf(CustomAccessibilityAction(text(TextKey.OUTLINE)) {
                                    vault.showOutline = true
                                    true
                                })
                            }.pointerInput(behavior) {
                                detectTapGestures { behavior.state.offset = 0f }
                            }.padding(horizontal = margin, vertical = Tokens.space2),
                            serif = file != null && fonts.serifTitle)
                    }
                    when {
                        list != null -> checklist(vault, source, options, list, highlighted)
                        model != null -> structured(vault, source, model, rows, images, jumpIndex ?: highlighted, tap)
                        reading != null -> note(vault, reading, highlighted)
                    }
                }
            }
            val bottom = Modifier.align(Alignment.BottomCenter)
                .then(if (readingPage) Modifier.windowInsetsPadding(safe.only(WindowInsetsSides.Bottom)) else Modifier)
            if (isList) {
                val deletion = options.deletion
                if (deletion != null && source == deletion.source && !vault.composing) {
                    Snackbar(Modifier.align(Alignment.BottomCenter).padding(bottom = inset, start = margin, end = margin),
                        action = {
                            TextButton({ vault.transform(source, { undoTaskDeletion(it, deletion) }) {
                                options.deletion = null
                                options.collapsed.clear()
                            } }, enabled = !vault.busy) { Text(text(TextKey.UNDO)) }
                        }, dismissAction = { Tool(TextKey.CLOSE, "close") { options.deletion = null } }) {
                        Text(text(TextKey.TASK_DELETED))
                    }
                }
            }
            val input = vault.cell
            if (input != null) {
                CellBar(vault, input, bottom)
                return@Box
            }
            if (vault.lastEdit != null && !vault.composing) {
                Snackbar(Modifier.align(Alignment.BottomCenter).padding(bottom = Tokens.rowAndroid * 2 + Tokens.space4,
                    start = margin, end = margin), action = {
                    TextButton(vault::undoBaseChange, enabled = !vault.busy) { Text(text(TextKey.UNDO)) }
                }, dismissAction = { Tool(TextKey.CLOSE, "close") { vault.lastEdit = null } }) {
                    Text(text(TextKey.CHANGE_SAVED))
                }
            }
            if (vault.adding) {
                TaskInput(vault, bottom) { options.reset(); reveal = true }
            } else {
                val actions: @Composable RowScope.() -> Unit = {
                        History(vault, -1)
                        History(vault, 1)
                        Tool(TextKey.SEARCH, "search") { vault.searching = true }
                        if (isList) {
                            TaskMenus(options) { scope.launch { state.scrollToItem(0) } }
                        } else if (file?.icon == "base") {
                            if (!vault.readOnly) {
                                RenameBase(vault, file)
                                board?.let { AddCard(vault, it) }
                            }
                        } else if (file != null && menu) {
                            HeadingMenu(vault) { vault.share(context, file) }
                        } else if (file != null) {
                            Tool(TextKey.SHARE, "download") {
                                vault.share(context, file)
                            }
                        }
                }
                val padding = PaddingValues(horizontal = Tokens.space2)
                if (!vault.canEdit || file == null) {
                    HorizontalFloatingToolbar(true, modifier = bottom.padding(bottom = Tokens.space4).height(Tokens.rowAndroid + Tokens.space4),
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
                                        vault.beginEditing(if (file.icon == "base") 0 else position.enter(state, blocks, headers, blockPadding))
                                    }
                                }) { Pixel(if (isList) "plus" else "pen") }
                        })
                }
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
    BackHandler { if (!vault.busy) vault.enterTitle(keepTemporary = true) }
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
