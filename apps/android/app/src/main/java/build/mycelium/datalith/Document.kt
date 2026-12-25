package build.mycelium.datalith

import android.view.KeyEvent.*
import androidx.compose.foundation.verticalScroll
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.layout.onSizeChanged
import build.mycelium.datalith.core.*
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun Document(vault: Vault, wide: Boolean = false, open: () -> Unit = {}) {
    val file = vault.current
    val isList = file?.icon == "todo"
    val page = vault.page
    val state = page.list
    val behavior = FloatingToolbarDefaults.exitAlwaysScrollBehavior(FloatingToolbarExitDirection.Bottom)
    val options = page.tasks
    val find = remember(page) { ReadingFind() }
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
        if (file?.icon == "note" && editor == null && !vault.previewing && (vault.catalog == null || vault.passage != null)) {
            value = withContext(Dispatchers.Default) { readNote(source) }
        }
    }.value }
    val headers = if (model?.hasProperties == true || !reading?.properties.isNullOrEmpty()) 2 else 1
    if (vault.previewing) {
        DisposableEffect(page, blocks, headers, blockPadding) {
            vault.previewPosition = { position.enter(state, blocks, headers, blockPadding) }
            onDispose { vault.previewPosition = null }
        }
    }
    LaunchedEffect(editor, model, reading) {
        if (!vault.previewing && editor == null && model != null && position.entry != null) {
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
    BackHandler(enabled = vault.naming) { if (!vault.busy) vault.enterTitle(onBack = true) }
    BackHandler(enabled = vault.editing && !vault.showFiles) { vault.finishEditing() }
    if (!vault.conflict && !vault.saveError) {
        vault.draft?.takeIf { it.taskSheet || it.input == Input.SUBTASK }?.let {
            key(it.input, it.path, it.line) { TaskSheet(vault, it, options) }
        }
    }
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
    if (vault.searching && !wide) SearchSheet(vault)
    val hit = vault.passage
    val mark = find.mark(model, hit, page, blockPadding)
    LaunchedEffect(vault.passageId, hit, model, reading, list) {
        if (hit == null || vault.passageId == vault.shownId || list == null && (reading == null || model == null && vault.catalog != null)) {
            return@LaunchedEffect
        }
        val query = vault.passageQuery
        val index = withContext(Dispatchers.Default) { passageIndex(hit, query, reading, list) }
        val row = if (model == null || index < headers) index else model.readerIndex(index - headers) + headers
        state.scrollToItem(row)
        vault.shownId = vault.passageId
    }
    Commands(vault) {
        if (editor == null && vault.canEdit && file?.icon in listOf("note", "base")) {
            bind(KEYCODE_E, TextKey.EDIT) {
                vault.showFiles = false
                vault.beginEditing(if (file?.icon == "base") 0 else position.enter(state, blocks, headers, blockPadding))
            }
        }
        if (isList) bind(KEYCODE_F, TextKey.SEARCH_LIST) { vault.showFiles = false; options.search = true }
        else if (file?.icon == "note" && editor == null) {
            bind(KEYCODE_F, TextKey.FIND_IN_NOTE) { vault.showFiles = false; vault.cancelRequestedEdit(); find.open = true }
        }
    }
    val ready = if (isList) list != null else file?.icon != "note" || model != null || reading != null
    val readingPage = !isList && editor == null && vault.cell == null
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
    var toolbarHeight by remember { mutableIntStateOf(0) }
    val density = androidx.compose.ui.platform.LocalDensity.current
    val clearance = maxOf(Tokens.rowAndroid * 2, with(density) { toolbarHeight.toDp() } + Tokens.space2)
    val inset = if (isList || !overflow) clearance else maxOf(clearance, with(density) { height.toDp() } * .45f)
    // Material computes the exit distance from the toolbar's parent. Include the
    // bottom system inset in that parent and pad the toolbar itself instead.
    val safe = WindowInsets.safeDrawing
    val pageInsets = if (readingPage) safe.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal) else safe
    Box(Modifier.fillMaxSize().windowInsetsPadding(pageInsets).imePadding()
        .then(if (scroll != null) Modifier.nestedScroll(scroll) else Modifier)) {
        if (file == null) {
            Column(Modifier.align(Alignment.Center).padding(bottom = inset)
                .verticalScroll(androidx.compose.foundation.rememberScrollState()).padding(Tokens.space6),
                verticalArrangement = Arrangement.spacedBy(Tokens.space4),
                horizontalAlignment = Alignment.CenterHorizontally) {
                DatalithMark(Modifier.size(Tokens.space12))
                if (vault.readOnly) {
                    Text(text(TextKey.PERSONAL_VAULT), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                    Button(open) { Text(text(TextKey.OPEN_FOLDER)) }
                } else Text(text(TextKey.START_WRITING), style = LocalFonts.current.body(27, bold = true),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            }
        } else if (file.icon == "base" && editor == null) {
            BasePage(vault, file, clearance = clearance)
        } else if (file.icon == "image") {
            val scrollImage = page.image
            Column(Modifier.fillMaxSize().padding(bottom = clearance).verticalScroll(scrollImage)) {
                FileTitle(vault, file, Modifier.padding(margin))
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
        } else if (ready) {
            val tap = if (model != null && vault.canEdit && !find.open && !vault.searching) remember(file?.path, source) {
                ReadingTap(vault, state, position, source)
            } else null
            if (model != null) RememberLine(page, blockPadding)
            CompositionLocalProvider(LocalPage provides page, LocalMark provides mark) {
                LazyColumn(Modifier.fillMaxSize().then(tap?.belowText ?: Modifier).onSizeChanged { height = it.height }, state = state, contentPadding = PaddingValues(top = Tokens.space6, bottom = inset)) {
                    item {
                        val title = Modifier.fillMaxWidth().padding(horizontal = margin, vertical = Tokens.space2)
                        FileTitle(vault, file, title, if (file.icon == "note") ({ find.open = true }) else null) { behavior.state.offset = 0f }
                    }
                    when {
                        list != null -> checklist(vault, source, options, list)
                        model != null -> structured(vault, source, model, rows, images, tap)
                        reading != null -> note(vault, reading)
                    }
                }
            }
        }
        if (vault.previewing && !find.open && !vault.searching) {
            var slow by remember { mutableStateOf(false) }
            LaunchedEffect(Unit) { kotlinx.coroutines.delay(5000); slow = true }
            if (vault.waitingToEdit || slow || vault.cacheWaiting) {
                Surface(Modifier.align(Alignment.BottomCenter).padding(bottom = clearance), color = rgba(colors().surfaceBar)) {
                    Column {
                        LinearProgressIndicator(Modifier.fillMaxWidth())
                        Row(Modifier.padding(horizontal = Tokens.space4), verticalAlignment = Alignment.CenterVertically) {
                            Text(text(TextKey.LOADING), Modifier.weight(1f))
                            TextButton(vault::cancelOpening) { Text(text(TextKey.CANCEL)) }
                        }
                    }
                }
            }
        }
        val bottom = Modifier.align(Alignment.BottomCenter)
            .onSizeChanged { toolbarHeight = it.height }
            .then(if (readingPage) Modifier.windowInsetsPadding(safe.only(WindowInsetsSides.Bottom)) else Modifier)
        if (find.open) {
            find.Bar(bottom)
            return@Box
        }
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
            Snackbar(Modifier.align(Alignment.BottomCenter).padding(bottom = clearance + Tokens.space4,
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
                    } else if (file != null && file.icon != "base") {
                        Tool(TextKey.SHARE, "share") {
                            vault.share(context, file)
                        }
                    }
            }
            val padding = PaddingValues(horizontal = Tokens.space2)
            val shape = if (LocalSquare.current) RectangleShape else androidx.compose.foundation.shape.CircleShape
            if (!vault.canEdit || file == null) {
                HorizontalFloatingToolbar(true, shape = shape, modifier = bottom.padding(bottom = Tokens.space4).height(Tokens.rowAndroid + Tokens.space4),
                    contentPadding = padding, scrollBehavior = scroll, content = actions)
            } else {
                val primary = if (isList) TextKey.ADD else TextKey.EDIT
                HorizontalFloatingToolbar(true, shape = shape, modifier = bottom, contentPadding = padding,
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

@Composable
fun Tool(key: TextKey, icon: String, enabled: Boolean = true, action: () -> Unit) {
    IconButton(action, Modifier.named(key).size(Tokens.rowAndroid), enabled = enabled) {
        Pixel(icon)
    }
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
            stack.asReversed().take(10).forEachIndexed { index, visit ->
                val item = visit.entry
                DropdownMenuItem({ Text(item.title) }, { menu = false; vault.select(item, direction * (index + 1)) },
                    leadingIcon = { Pixel(item.icon) })
            }
        }
    }
}
