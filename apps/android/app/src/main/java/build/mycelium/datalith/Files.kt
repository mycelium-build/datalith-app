package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.style.TextOverflow
import build.mycelium.datalith.core.*

internal val Entry.openable get() = readable || icon == "image"

fun visibleEntries(entries: List<Entry>, expanded: Collection<String>): List<Entry> {
    val children = entries.groupBy { it.parent }
    fun visit(parent: String): List<Entry> = children[parent].orEmpty().flatMap {
        if (it.folder && it.path in expanded) listOf(it) + visit(it.path) else listOf(it)
    }
    return visit("")
}

@Composable
fun Files(vault: Vault, open: () -> Unit, state: LazyListState, visible: Boolean, settings: () -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val indentLimit = maxWidth / 4
    val rows = remember(vault.entries, vault.expanded.toList()) { visibleEntries(vault.entries, vault.expanded) }
    val path = vault.current?.path
    LaunchedEffect(visible, path, vault.previewing) {
        if (!visible || vault.previewing || path == vault.lastRevealed) return@LaunchedEffect
        val index = rows.indexOfFirst { it.path == path }
        if (index >= 0 && state.layoutInfo.visibleItemsInfo.none { it.key == path }) state.scrollToItem(index)
        vault.lastRevealed = path
    }
    var switcher by remember { mutableStateOf(false) }
    var create by remember { mutableStateOf(false) }
    val choose = fileActions(vault)
    val fonts = LocalFonts.current
    val accent = rgba(colors().textLink)
    Column(Modifier.fillMaxSize().padding(horizontal = Tokens.space4)) {
        Title(text(TextKey.FILES), Modifier.padding(vertical = Tokens.space6, horizontal = Tokens.space2))
        var recovery by remember { mutableStateOf(false) }
        if (recovery) RecoveryMenu(vault) { recovery = false }
        val enabled = !vault.busy && (!vault.composing || vault.editing || vault.editingCreation)
        LazyColumn(Modifier.weight(1f), state = state) {
            if (vault.entries.isEmpty() || vault.indexState == IndexState.ERROR) item {
                Text(text(when (vault.indexState) {
                    IndexState.LOADING -> TextKey.LOADING
                    IndexState.ERROR -> TextKey.UNAVAILABLE
                    else -> TextKey.EMPTY_VAULT
                }))
            }
            items(rows, key = { it.path }) { item ->
                val expanded = item.path in vault.expanded
                val selected = vault.current == item
                val ambiguous = vault.ambiguous(item.path)
                val toggle = {
                    if (expanded) vault.expanded.remove(item.path) else vault.expanded.add(item.path)
                    vault.rememberFolders()
                    true
                }
                var menu by remember { mutableStateOf(false) }
                Box {
                Surface(modifier = Modifier.animateItem().combinedClickable(
                    enabled = enabled && !ambiguous,
                    onLongClick = if (ambiguous || vault.readOnly && !item.openable) null else ({ menu = true }),
                    onClick = { if (item.folder) toggle() else vault.select(item) },
                ).semantics {
                    this.selected = selected
                    if (item.folder && !ambiguous) {
                        if (expanded) collapse(action = toggle) else expand(action = toggle)
                    }
                }, shape = RectangleShape,
                    color = if (selected) rgba(colors().selection) else Color.Transparent,
                    contentColor = if (selected) accent else if (ambiguous || !item.folder && !item.openable) rgba(colors().textMuted)
                        else rgba(colors().text),
                ) {
                    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
                        .padding(horizontal = Tokens.space3).padding(start = minOf(indentLimit, Tokens.iconMd * item.path.count { it == '/' })),
                        verticalAlignment = Alignment.CenterVertically) {
                        Pixel(if (expanded) "folder-open" else item.icon)
                        Text(if (ambiguous) text(TextKey.OCCUPIED_PATH) + item.title else item.title, Modifier.padding(start = Tokens.space3).weight(1f), style = fonts.body())
                        if (item.folder) Pixel(if (expanded) "chevron-down" else "chevron-right", Tokens.iconSm)
                    }
                }
                if (menu) FileMenu(item, !vault.creating, { menu = false }, locked = vault.readOnly || vault.composing) { choose(it, item) }
                }
            }
        }
        vault.deleted?.let { deleted ->
            LaunchedEffect(deleted) {
                kotlinx.coroutines.delay(10000)
                vault.deleted = null
            }
            Snackbar(action = {
                val option = vault.undoOptions.firstOrNull { it.path == deleted.path }
                TextButton({ option?.let(vault::undoDelete) }, enabled = enabled && option != null) { Text(text(TextKey.UNDO)) }
            }) { Text(deleted.title + text(TextKey.DELETED)) }
        }
        HorizontalDivider(color = rgba(colors().hairline))
        Row(Modifier.fillMaxWidth().padding(vertical = Tokens.space2), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).clickable(enabled || vault.previewing) { vault.cancelRequestedEdit(); switcher = true },
                    verticalAlignment = Alignment.CenterVertically) {
                    Pixel("folder")
                    Text(vault.name, Modifier.weight(1f).padding(horizontal = Tokens.space2), maxLines = 2,
                        overflow = TextOverflow.Ellipsis, style = fonts.body())
                    Column {
                        Pixel("chevron-up", Tokens.iconSm)
                        Pixel("chevron-down", Tokens.iconSm)
                    }
                }
            }
            if (vault.readOnly && vault.activeTree == null) {
                IconButton({ vault.error = text(TextKey.READ_ONLY) }, Modifier.size(Tokens.rowAndroid)
                    .named(TextKey.CREATE).semantics { stateDescription = text(TextKey.READ_ONLY) }) {
                    Pixel("plus", tint = rgba(colors().text).copy(alpha = Tokens.opacityDisabled))
                }
            } else if (!vault.readOnly) Box {
                Box(Modifier.size(Tokens.rowAndroid).named(TextKey.CREATE).combinedClickable(
                    enabled = enabled && !vault.creating, role = Role.Button,
                    onClickLabel = text(TextKey.NEW_NOTE), onLongClickLabel = text(TextKey.CREATE),
                    onLongClick = { create = true }, onClick = { choose(TextKey.NEW_NOTE, null) }),
                    contentAlignment = Alignment.Center) { Pixel("plus") }
                DropdownMenuPopup(create, { create = false },
                    popupPositionProvider = MenuDefaults.rememberDropdownMenuPopupPositionProvider(MenuAnchorPosition.Above)) {
                    DropdownMenuGroup(MenuDefaults.groupShapes()) {
                        mapOf(TextKey.NEW_FOLDER to "folder", TextKey.NEW_TASKS to "todo",
                            TextKey.NEW_BASE to "base").forEach { (type, icon) ->
                            DropdownMenuItem({ Text(text(type)) }, { create = false; choose(type, null) }, leadingIcon = { Pixel(icon) })
                        }
                        val newest = vault.undoOptions.firstOrNull()
                        if (newest != null || vault.recoveryCopies.isNotEmpty()) {
                            HorizontalDivider()
                            if (newest != null) DropdownMenuItem({
                                Text(text(TextKey.UNDO) + " " + newest.path.substringAfterLast('/'))
                            }, { create = false; vault.undoDelete(newest) }, enabled = !vault.composing &&
                                newest.occupiedPath == null && newest.missingParent == null,
                                leadingIcon = { Pixel("undo") })
                            val label = if (newest == null) TextKey.RECOVERY_COPIES else TextKey.UNDO_OPTIONS
                            DropdownMenuItem({ Text(text(label)) }, { create = false; recovery = true },
                                enabled = !vault.composing, leadingIcon = { Pixel("trash") })
                        }
                    }
                }
            }
            IconButton(settings, Modifier.named(TextKey.SETTINGS), enabled = enabled || vault.previewing) { Pixel("gear") }
        }
    }
    if (switcher) VaultSwitcher(vault, open) { switcher = false }
}

@Composable
internal fun fileActions(vault: Vault): (TextKey, Entry?) -> Unit {
    var kind by remember { mutableStateOf<TextKey?>(null) }
    var target by remember { mutableStateOf<Entry?>(null) }
    val context = LocalContext.current
    fun choose(action: TextKey, item: Entry?) {
        target = item
        when (action) {
            TextKey.NEW_NOTE -> vault.create(action, text(action), item?.destination.orEmpty())
            TextKey.DUPLICATE -> vault.duplicate(requireNotNull(item))
            TextKey.DELETE -> vault.delete(requireNotNull(item))
            TextKey.SHARE -> vault.share(context, requireNotNull(item))
            TextKey.COPY_DATALITH_LINK -> {
                val url = vault.link(requireNotNull(item))
                if (url == null) vault.error = text(TextKey.INVALID_DATALITH_LINK)
                else {
                    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(text(action), url))
                    vault.copiedLink++
                }
            }
            TextKey.COPY_PATH -> context.getSystemService(ClipboardManager::class.java)
                .setPrimaryClip(ClipData.newPlainText(text(action), requireNotNull(item).path))
            else -> kind = action
        }
    }
    val close = { kind = null }
    when (val type = kind) {
        null -> Unit
        TextKey.MOVE_TO -> MoveDialog(vault, requireNotNull(target), close)
        TextKey.RENAME -> {
            val item = requireNotNull(target)
            val name = item.path.substringAfterLast('/')
            InputDialog(type, type, close, if (item.folder) name else name.substringBeforeLast('.')) {
                vault.relocate(item, it)
            }
        }
        else -> InputDialog(type, TextKey.CREATE, close, "") { vault.create(type, it, target?.destination.orEmpty()) }
    }
    return ::choose
}

@Composable
internal fun FileTitle(vault: Vault, file: Entry, modifier: Modifier = Modifier,
    find: (() -> Unit)? = null, reveal: () -> Unit = {}) {
    var menu by remember(file) { mutableStateOf(false) }
    val choose = fileActions(vault)
    Box(modifier) {
        Title(file.title, Modifier.clickable(role = Role.Button) { vault.cancelRequestedEdit(); reveal(); menu = true },
            serif = file.icon != "base" && LocalFonts.current.serifTitle, underlined = true)
        if (menu) FileMenu(file, false, { menu = false }, find,
            vault.busy || vault.readOnly || vault.composing, true) { choose(it, file) }
    }
}

private val Entry.destination get() = if (folder) path else parent

@Composable
private fun FileMenu(item: Entry, canCreate: Boolean, close: () -> Unit,
    find: (() -> Unit)? = null, locked: Boolean = false, titleMenu: Boolean = false, choose: (TextKey) -> Unit) {
    DropdownMenu(true, close) {
        if (find != null) {
            DropdownMenuItem({ Text(text(TextKey.FIND_IN_NOTE)) }, { close(); find() }, leadingIcon = { Pixel("search") })
            HorizontalDivider()
        }
        val actions = listOf(TextKey.NEW_NOTE to "note", TextKey.NEW_FOLDER to "folder-plus",
            TextKey.RENAME to "pen", TextKey.MOVE_TO to "folder", TextKey.DUPLICATE to "copy",
            TextKey.COPY_PATH to "link", TextKey.COPY_DATALITH_LINK to "link", TextKey.SHARE to "share", TextKey.DELETE to "trash")
        for ((key, icon) in actions) {
            if (titleMenu && (key == TextKey.NEW_NOTE || key == TextKey.NEW_FOLDER)) continue
            if (key == TextKey.COPY_DATALITH_LINK && !item.openable) continue
            if (locked && key != TextKey.COPY_PATH && key != TextKey.COPY_DATALITH_LINK && key != TextKey.SHARE) {
                DropdownMenuItem({ Text(text(key)) }, {}, enabled = false, leadingIcon = { Pixel(icon) })
                continue
            }
            if (item.folder && key == TextKey.SHARE) continue
            if (key == TextKey.DELETE) DeleteItem { close(); choose(key) }
            else DropdownMenuItem({ Text(text(key)) }, { close(); choose(key) },
                enabled = canCreate || key != TextKey.NEW_NOTE, leadingIcon = { Pixel(icon) })
        }
    }
}

@Composable
internal fun InputDialog(key: TextKey, action: TextKey, close: () -> Unit, initial: String, submit: (String) -> Unit) {
    var value by remember { mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length))) }
    val invalid = remember(value.text) { invalidNameText(value.text) }
    val cancel = confirmDiscard({ value.text != initial }, close)
    val focus = remember { FocusRequester() }
    AlertDialog(onDismissRequest = cancel, title = { Text(text(key)) },
        text = {
            Column {
                OutlinedTextField(value, { value = it }, Modifier.focusRequester(focus), singleLine = true, shape = RectangleShape)
                if (value.text.isNotEmpty() && invalid != null) {
                    Text(invalid, color = MaterialTheme.colorScheme.error)
                }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = {
            TextButton({ submit(value.text.trim()); close() },
                enabled = invalid == null) { Text(text(action)) }
        },
        dismissButton = { TextButton(cancel, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) } })
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MoveDialog(vault: Vault, item: Entry, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var selected by remember { mutableStateOf<String?>(null) }
    val folders = remember(item, vault.entries) {
        listOf("") + vault.entries.filter { it.folder && it != item && !it.path.startsWith(item.path + "/") }.map { it.path }
    }
    ModalBottomSheet(onDismissRequest = close, sheetState = rememberBottomSheetState(
        initialValue = SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))) {
        Column(Modifier.fillMaxSize().imePadding().padding(horizontal = Tokens.space4)) {
            Text(text(TextKey.MOVE_TO), style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth(), singleLine = true,
                placeholder = { Text(text(TextKey.FILTER_FOLDERS)) })
            LazyColumn(Modifier.weight(1f)) {
                items(folders.filter { it.ifEmpty { vault.name }.contains(query, true) }) { path ->
                    ListItem(onClick = { selected = path }, enabled = path != item.parent,
                        leadingContent = { Pixel("folder") },
                        trailingContent = { if (selected == path) Pixel("check", tint = rgba(colors().accent)) }) {
                        Text(path.ifEmpty { vault.name })
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(close, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) }
                Button({ vault.relocate(item, requireNotNull(selected), move = true); close() },
                    enabled = selected != null && !vault.busy) { Text(text(TextKey.MOVE)) }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun VaultSwitcher(vault: Vault, open: () -> Unit, close: () -> Unit) {
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
    ModalBottomSheet(onDismissRequest = close, sheetState = sheet, containerColor = rgba(colors().surface)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.space2),
            verticalAlignment = Alignment.CenterVertically) {
            Tool(TextKey.CLOSE, "close", action = close)
            Text(text(TextKey.VAULTS), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            TextButton({ close(); vault.home() }, colors = neutralButtonColors()) { Text(text(TextKey.HOME)) }
        }
        BoxWithConstraints {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())
                .heightIn(min = maxHeight * 0.45f).padding(Tokens.space4)) {
                VaultChoices(vault, open, switching = true, close)
            }
        }
    }
}
