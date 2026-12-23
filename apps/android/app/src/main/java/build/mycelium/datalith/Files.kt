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
    LaunchedEffect(visible, path) {
        if (!visible || path == vault.lastRevealed) return@LaunchedEffect
        val index = rows.indexOfFirst { it.path == path }
        if (index >= 0 && state.layoutInfo.visibleItemsInfo.none { it.key == path }) state.scrollToItem(index)
        vault.lastRevealed = path
    }
    var switcher by remember { mutableStateOf(false) }
    var create by remember { mutableStateOf(false) }
    var kind by remember { mutableStateOf<TextKey?>(null) }
    var target by remember { mutableStateOf<Entry?>(null) }
    val context = LocalContext.current
    fun choose(action: TextKey, item: Entry? = null) {
        target = item
        when (action) {
            TextKey.NEW_NOTE -> vault.create(action, text(action), item?.destination.orEmpty())
            TextKey.DUPLICATE -> vault.duplicate(requireNotNull(item))
            TextKey.DELETE -> vault.delete(requireNotNull(item))
            TextKey.SHARE -> vault.share(context, requireNotNull(item))
            TextKey.COPY_PATH -> context.getSystemService(ClipboardManager::class.java)
                .setPrimaryClip(ClipData.newPlainText(text(action), requireNotNull(item).path))
            else -> kind = action
        }
    }
    val fonts = LocalFonts.current
    val accent = rgba(colors().accent)
    Column(Modifier.fillMaxSize().padding(horizontal = Tokens.space4)) {
        Title(text(TextKey.FILES), Modifier.padding(vertical = Tokens.space6, horizontal = Tokens.space2))
        var recovery by remember { mutableStateOf(false) }
        if (recovery) RecoveryMenu(vault) { recovery = false }
        val enabled = !vault.busy && (!vault.composing || vault.editing)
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
                    onLongClick = if (vault.readOnly || ambiguous) null else ({ menu = true }),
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
                    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid + Tokens.space1)
                        .padding(horizontal = Tokens.space3).padding(start = minOf(indentLimit, Tokens.iconMd * item.path.count { it == '/' })),
                        verticalAlignment = Alignment.CenterVertically) {
                        Pixel(if (expanded) "folder-open" else item.icon)
                        Text(if (ambiguous) text(TextKey.OCCUPIED_PATH) + item.title else item.title, Modifier.padding(start = Tokens.space3).weight(1f), style = fonts.body())
                        if (item.folder) Pixel(if (expanded) "chevron-down" else "chevron-right", Tokens.iconSm)
                    }
                }
                if (menu) FileMenu(item, { menu = false }) { choose(it, item) }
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
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).clickable(enabled) { switcher = true },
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
            if (!vault.readOnly) Box {
                IconButton({ create = true }, Modifier.named(TextKey.CREATE), enabled = enabled) { Pixel("plus") }
                DropdownMenuPopup(create, { create = false },
                    popupPositionProvider = MenuDefaults.rememberDropdownMenuPopupPositionProvider(MenuAnchorPosition.Above)) {
                    DropdownMenuGroup(MenuDefaults.groupShapes()) {
                        mapOf(TextKey.NEW_NOTE to "note", TextKey.NEW_FOLDER to "folder", TextKey.NEW_TASKS to "todo",
                            TextKey.NEW_BASE to "base").forEach { (type, icon) ->
                            DropdownMenuItem({ Text(text(type)) }, { create = false; choose(type) }, leadingIcon = { Pixel(icon) })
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
            IconButton(settings, Modifier.named(TextKey.SETTINGS), enabled = enabled) { Pixel("gear") }
        }
    }
    if (switcher) VaultSwitcher(vault, open) { switcher = false }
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
}

private val Entry.destination get() = if (folder) path else parent

@Composable
private fun FileMenu(item: Entry, close: () -> Unit, choose: (TextKey) -> Unit) {
    DropdownMenu(true, close) {
        val actions = listOf(TextKey.NEW_NOTE to "note", TextKey.NEW_FOLDER to "folder-plus",
            TextKey.RENAME to "pen", TextKey.MOVE_TO to "folder", TextKey.DUPLICATE to "copy",
            TextKey.COPY_PATH to "link", TextKey.SHARE to "download", TextKey.DELETE to "trash")
        for ((key, icon) in actions) {
            if (item.folder && key == TextKey.SHARE) continue
            DropdownMenuItem({ Text(text(key)) }, { close(); choose(key) }, leadingIcon = { Pixel(icon) })
        }
    }
}

@Composable
internal fun InputDialog(key: TextKey, action: TextKey, close: () -> Unit, initial: String, submit: (String) -> Unit) {
    var value by remember { mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length))) }
    val name = value.text.trim()
    val cancel = confirmDiscard({ value.text != initial }, close)
    val focus = remember { FocusRequester() }
    AlertDialog(onDismissRequest = cancel, title = { Text(text(key)) },
        text = {
            Column {
                OutlinedTextField(value, { value = it }, Modifier.focusRequester(focus), singleLine = true, shape = RectangleShape)
                if (name.isNotEmpty() && !validName(name)) {
                    Text(nameError(name), color = MaterialTheme.colorScheme.error)
                }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = {
            TextButton({ submit(name); close() },
                enabled = validName(name)) { Text(text(action)) }
        },
        dismissButton = { TextButton(cancel, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) } })
}

fun validName(value: String) = value.isNotBlank() && !value.trimStart().startsWith('.') &&
    !value.endsWith('.') && !value.endsWith(' ') && refusedCharacter(value) == null

internal fun nameError(value: String): String {
    val bad = refusedCharacter(value) ?: if (value.trimStart().startsWith('.')) '.' else value.lastOrNull()
    val shown = if (bad == null) "" else if (bad.isISOControl()) "U+" + bad.code.toString(16).padStart(4, '0') else bad.toString()
    return text(TextKey.NAME) + " · " + text(TextKey.ERROR) + " «" + shown + "»"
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
private fun VaultSwitcher(vault: Vault, open: () -> Unit, close: () -> Unit) {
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
