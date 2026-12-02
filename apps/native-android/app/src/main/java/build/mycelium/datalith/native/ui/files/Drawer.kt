package build.mycelium.datalith.native.ui.files

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.shell.ActionBar
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.shell.Tool
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.todo.TodoSheetContent
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import uniffi.datalith_android_ffi.BaseLayout
import uniffi.datalith_android_ffi.EntryKind

fun entryIcon(kind: EntryKind) =
    when (kind) {
        EntryKind.FOLDER -> R.drawable.folder
        EntryKind.NOTE -> R.drawable.note
        EntryKind.TODO -> R.drawable.todo
        EntryKind.BASE -> R.drawable.base
        EntryKind.OTHER -> R.drawable.file
    }

@Composable
fun ReadOnlyChip() {
    Text(
        "Read only",
        Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = colors.muted,
        fontSize = 12.sp,
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Drawer(s: WorkspaceState, vm: Workspace, modifier: Modifier, docked: Boolean = false) {
    Column(modifier.fillMaxHeight().background(colors.drawer)) {
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = 52.dp)
                .clickable { vm.sheet(Sheet.Vaults) }
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                s.vault?.name.orEmpty(),
                Modifier.weight(1f),
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 16.sp,
            )
            if (s.readOnly) ReadOnlyChip()
            Glyph(R.drawable.chevron_down, "Switch vault")
        }
        if (s.rows.isEmpty())
            Text(
                "No files yet",
                Modifier.padding(16.dp),
                fontFamily = pixel,
                color = colors.muted,
                fontSize = 13.sp,
            )
        val active =
            remember(s.rows, s.document?.path) {
                s.rows.indexOfFirst { it.entry.path == s.document?.path }
            }
        val scroll = rememberLazyListState(initialFirstVisibleItemIndex = active.coerceAtLeast(0))
        val currentActive by rememberUpdatedState(active)
        val openingOverlay = s.drawer && !docked
        LaunchedEffect(openingOverlay, s.vault?.uri) {
            if (!openingOverlay || s.document == null) return@LaunchedEffect
            val active = snapshotFlow { currentActive }.first { it >= 0 }
            if (
                active >= 0 &&
                    scroll.layoutInfo.visibleItemsInfo.none {
                        it.index == active &&
                            it.offset >= 0 &&
                            it.offset + it.size <= scroll.layoutInfo.viewportEndOffset
                    }
            )
                scroll.scrollToItem(active)
        }
        var reveal by remember { mutableStateOf<String?>(null) }
        LaunchedEffect(reveal, s.rows) {
            val parent = reveal ?: return@LaunchedEffect
            if (parent !in s.expanded) return@LaunchedEffect
            reveal = null
            val index = s.rows.indexOfFirst { it.entry.path.startsWith("$parent/") }
            if (index < 0) return@LaunchedEffect
            withFrameNanos {}
            val layout = scroll.layoutInfo
            val child = layout.visibleItemsInfo.firstOrNull { it.index == index }
            val anchor = layout.visibleItemsInfo.firstOrNull { it.index == index - 1 }
            val bottom =
                child?.let { it.offset + it.size } ?: anchor?.let { it.offset + 2 * it.size }
            if (bottom != null && bottom > layout.viewportEndOffset)
                scroll.animateScrollBy((bottom - layout.viewportEndOffset).toFloat())
        }
        var dragged by remember { mutableStateOf<String?>(null) }
        var position by remember { mutableFloatStateOf(0f) }
        fun target(): String? {
            val item =
                scroll.layoutInfo.visibleItemsInfo.find {
                    position >= it.offset && position < it.offset + it.size
                }
            if (item == null)
                return "".takeIf { position >= 0 && position < scroll.layoutInfo.viewportEndOffset }
            val row = s.rows.getOrNull(item.index)?.entry ?: return null
            return row.path.takeIf {
                row.kind == EntryKind.FOLDER && it != dragged && !it.startsWith("$dragged/")
            }
        }
        val edge = with(LocalDensity.current) { 40.dp.toPx() }
        LaunchedEffect(dragged, position) {
            if (dragged != null) {
                val distance =
                    when {
                        position < edge -> -edge / 4
                        position > scroll.layoutInfo.viewportEndOffset - edge -> edge / 4
                        else -> 0f
                    }
                while (distance != 0f && scroll.scrollBy(distance) != 0f) delay(24)
            }
        }
        val drop = if (dragged != null) target() else null
        Box(Modifier.fillMaxWidth().weight(1f).clipToBounds()) {
            LazyColumn(
                Modifier.fillMaxSize().pointerInput(s.rows, s.readOnly) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val item =
                            scroll.layoutInfo.visibleItemsInfo.find {
                                down.position.y >= it.offset &&
                                    down.position.y < it.offset + it.size
                            } ?: return@awaitEachGesture
                        val path = s.rows[item.index].entry.path
                        val hold = awaitLongPressOrCancellation(down.id) ?: return@awaitEachGesture
                        try {
                            do {
                                val change =
                                    awaitPointerEvent(PointerEventPass.Initial).changes.first()
                                change.consume()
                                if (
                                    !s.readOnly &&
                                        (change.position - hold.position).getDistance() >
                                            viewConfiguration.touchSlop
                                )
                                    dragged = path
                                position = change.position.y
                                if (!change.pressed) {
                                    if (dragged == null) vm.rowActions(path)
                                    else target()?.let { vm.move(path, it) }
                                }
                            } while (change.pressed)
                        } finally {
                            dragged = null
                        }
                    }
                },
                state = scroll,
            ) {
                items(s.rows, key = { it.entry.path }) { row ->
                    val e = row.entry
                    val selected = e.path == s.document?.path || e.path == drop
                    Row(
                        Modifier.fillMaxWidth()
                            .alpha(if (e.path == dragged) .4f else 1f)
                            .then(
                                if (selected)
                                    Modifier.background(colors.accent.copy(alpha = .12f))
                                        .border(1.dp, colors.accent)
                                else Modifier
                            )
                            .semantics {
                                onLongClick {
                                    vm.rowActions(e.path)
                                    true
                                }
                            }
                            .clickable {
                                if (e.kind == EntryKind.FOLDER) {
                                    reveal = e.path.takeUnless { it in s.expanded }
                                    vm.expand(e.path)
                                } else vm.open(e.path)
                            }
                            .heightIn(min = 48.dp)
                            .padding(
                                start = (16 + 16 * row.depth).dp,
                                end = 16.dp,
                                top = 6.dp,
                                bottom = 6.dp,
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Glyph(
                            if (e.kind == EntryKind.FOLDER && e.path in s.expanded)
                                R.drawable.folder_open
                            else entryIcon(e.kind)
                        )
                        Text(
                            e.name,
                            fontSize = 16.sp,
                            lineHeight = 22.sp,
                            color = colors.fg,
                            maxLines =
                                if (LocalDensity.current.fontScale >= 1.5f) Int.MAX_VALUE else 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            val lifted = s.rows.firstOrNull { dragged != null && it.entry.path == dragged }
            if (lifted != null) {
                Row(
                    Modifier.offset {
                            IntOffset(8.dp.roundToPx(), position.toInt() - 24.dp.roundToPx())
                        }
                        .shadow(4.dp, RoundedCornerShape(8.dp))
                        .background(colors.drawer)
                        .padding(12.dp)
                        .clearAndSetSemantics {},
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Glyph(entryIcon(lifted.entry.kind))
                    Text(lifted.entry.name, color = colors.fg, fontSize = 16.sp)
                }
            }
        }
        val path = s.document?.path.orEmpty()
        ActionBar {
            Tool(
                R.drawable.note_plus,
                "New note",
                !s.readOnly,
                "More file types",
                { vm.sheet(Sheet.NewFile) },
            ) {
                vm.name(FileAction.Note, path)
            }
            Tool(R.drawable.folder_plus, "New folder", !s.readOnly) { vm.name(FileAction.Folder, path) }
            Tool(R.drawable.pen, "Rename", !s.readOnly && path.isNotEmpty()) {
                vm.name(FileAction.Rename, path)
            }
            Tool(R.drawable.gear, "Settings") { vm.settings() }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Action(
    label: String,
    icon: Int,
    tint: Color = colors.fg,
    hold: (() -> Unit)? = null,
    click: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(onClick = click, onLongClick = hold)
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon, tint = tint)
        Text(label, color = tint, fontSize = 16.sp)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VaultSheet(s: WorkspaceState, vm: Workspace, picker: () -> Unit) {
    val clipboard = LocalClipboardManager.current
    val uriHandler = LocalUriHandler.current
    val taskSheet = s.sheet == Sheet.TodoTask
    build.mycelium.datalith.native.shell.AdaptiveSheet(
        onDismissRequest = { if (taskSheet) vm.closeTask() else vm.sheet(null) },
        sheetState =
            rememberModalBottomSheetState(
                skipPartiallyExpanded = true,
                confirmValueChange = { value ->
                    if (value == SheetValue.Hidden && taskSheet) {
                        vm.closeTask()
                        false
                    } else true
                },
            ),
    ) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding()) {
            when (s.sheet) {
                Sheet.Remove -> Action("Remove from recents", R.drawable.close) { vm.remove() }
                Sheet.Vaults -> {
                    for (r in s.recents + VaultRepository.documentation) Action(
                        r.name,
                        if (s.vault == r) R.drawable.check else R.drawable.folder,
                        hold =
                            if (r == VaultRepository.documentation) null
                            else ({ vm.sheet(Sheet.Remove, r.uri) }),
                    ) {
                        vm.sheet(null)
                        vm.openVault(r.uri)
                    }
                    Action("Open folder…", R.drawable.folder_open) {
                        vm.sheet(null)
                        picker()
                    }
                }
                Sheet.BaseViews ->
                    s.document?.base?.let { base ->
                        for (view in base.views) {
                            val icon =
                                when (view.layout) {
                                    BaseLayout.TABLE -> R.drawable.base
                                    BaseLayout.LIST -> R.drawable.menu
                                    BaseLayout.CARDS -> R.drawable.image
                                    BaseLayout.KANBAN -> R.drawable.layout_dashboard
                                    BaseLayout.GRAPH -> R.drawable.graph
                                }
                            Row(
                                Modifier.fillMaxWidth()
                                    .clickable { vm.selectBaseView(view.name) }
                                    .heightIn(min = 48.dp)
                                    .padding(horizontal = 16.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Glyph(icon)
                                Text(view.name, Modifier.weight(1f), color = colors.fg)
                                if (view == base.selected)
                                    Glyph(R.drawable.check, "Selected", colors.accent)
                            }
                        }
                        if (!s.readOnly && base.selected?.layout == BaseLayout.GRAPH)
                            Action("Edit definition", R.drawable.pen) {
                                vm.sheet(null)
                                vm.startEdit(0)
                            }
                    }
                Sheet.BaseRow,
                Sheet.Actions -> {
                    val baseRow = s.sheet == Sheet.BaseRow
                    if (baseRow) Action("Open", R.drawable.note) { vm.openBaseRow(s.target) }
                    val folder =
                        s.rows.any {
                            it.entry.path == s.target && it.entry.kind == EntryKind.FOLDER
                        }
                    if (!s.readOnly) {
                        if (!baseRow) {
                            for ((action, icon) in creationActions) Action(action.label, icon) {
                                vm.name(action, s.target)
                            }
                            HorizontalDivider(color = colors.hairline)
                        }
                        if (baseRow && s.cardGroup != null)
                            Action("Move to ›", R.drawable.arrow_right) {
                                vm.sheet(Sheet.KanbanMove)
                            }
                        Action("Rename", R.drawable.pen) { vm.name(FileAction.Rename, s.target) }
                        if (!baseRow)
                            Action("Move to…", R.drawable.folder_open) { vm.destinations() }
                        if (!folder) Action("Duplicate", R.drawable.file) { vm.duplicate() }
                        HorizontalDivider(color = colors.hairline)
                    }
                    Action("Copy vault-relative path", R.drawable.file) {
                        clipboard.setText(AnnotatedString(s.target))
                        vm.sheet(null)
                    }
                    if (!s.readOnly) {
                        HorizontalDivider(color = colors.hairline)
                        Action("Delete", R.drawable.close, MaterialTheme.colorScheme.error) {
                            vm.delete()
                        }
                    }
                }
                Sheet.KanbanMove -> {
                    for (group in s.document?.base?.page?.groups.orEmpty()) {
                        val current = group.valueJson == s.cardGroup
                        Action(
                            group.heading.orEmpty(),
                            if (current) R.drawable.check else R.drawable.layout_dashboard,
                        ) {
                            if (current) vm.sheet(null) else vm.moveCard(s.target, group)
                        }
                    }
                }
                Sheet.NewFile -> {
                    val path = s.document?.path.orEmpty()
                    Action("New todo", R.drawable.todo) { vm.name(FileAction.Todo, path) }
                    Action("New base", R.drawable.base) { vm.name(FileAction.Base, path) }
                }
                Sheet.Name -> NameField(s, vm)
                Sheet.Move ->
                    FolderChoices(s.vault?.name.orEmpty(), s.folders) { vm.move(s.target, it) }
                Sheet.Link -> {
                    Action("Open", R.drawable.arrow_right) {
                        vm.sheet(null)
                        vm.openLink(s.link, s.wiki, uriHandler::openUri)
                    }
                    Action("Copy link", R.drawable.file) {
                        clipboard.setText(AnnotatedString(s.link))
                        vm.sheet(null)
                    }
                }
                Sheet.TodoTask,
                Sheet.TodoFilter,
                Sheet.TodoSortOrder -> TodoSheetContent(s, vm)
                null -> Unit
            }
            build.mycelium.datalith.native.shell.ToastHost(
                vm.toasts,
                Modifier.align(Alignment.CenterHorizontally).padding(bottom = 8.dp),
            )
        }
    }
}

private val creationActions =
    listOf(
        FileAction.Note to R.drawable.note_plus,
        FileAction.Todo to R.drawable.todo,
        FileAction.Base to R.drawable.base,
        FileAction.Folder to R.drawable.folder_plus,
    )

@Composable
private fun NameField(s: WorkspaceState, vm: Workspace) {
    val renaming = s.fileAction == FileAction.Rename
    val folder = s.rows.any { it.entry.path == s.target && it.entry.kind == EntryKind.FOLDER }
    val initial = if (renaming) s.target.substringAfterLast('/') else s.fileAction.defaultName
    val selection =
        if (renaming && !folder) initial.substringBeforeLast('.').length else initial.length
    var value by
        androidx.compose.runtime.saveable.rememberSaveable(
            s.fileAction,
            s.target,
            stateSaver = TextFieldValue.Saver,
        ) {
            mutableStateOf(TextFieldValue(initial, TextRange(0, selection)))
        }
    val focus = remember { FocusRequester() }
    val ime = LocalSoftwareKeyboardController.current
    Column(
        Modifier.fillMaxWidth().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(s.fileAction.label, fontFamily = pixel, fontSize = 16.sp, color = colors.fg)
        BasicTextField(
            value,
            { value = it },
            Modifier.fillMaxWidth().focusRequester(focus).heightIn(min = 48.dp),
            singleLine = true,
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.chrome, fontSize = 18.sp),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { vm.submit(value.text) }),
        )
    }
    LaunchedEffect(LocalView.current) {
        focus.requestFocus()
        ime?.show()
    }
}

@Composable
fun FolderChoices(vaultName: String, folders: List<String>, choose: (String) -> Unit) {
    for (folder in folders) Action(folder.ifEmpty { vaultName }, R.drawable.folder) {
        choose(folder)
    }
}
