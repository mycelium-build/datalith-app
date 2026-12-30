package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first

@Composable
fun Editor(folder: Folder, draft: Draft) {
    val context = LocalContext.current
    val mono = styles.codeResource
    val field = remember(draft) { SourceField(context, draft).apply { typeface = resources.getFont(mono) } }
    val scope = rememberCoroutineScope()
    val done: () -> Unit = {
        field.keyboard(false)
        scope.launch { folder.ui.editing.finish() }
    }
    var pad by remember { mutableStateOf(false) }
    var find by remember { mutableStateOf(false) }
    var padHeight by remember { mutableStateOf(0.dp) }
    var returning by remember { mutableStateOf(false) }
    val keyboard = {
        returning = padHeight > 0.dp && pad
        pad = false
        find = false
        field.keyboard(true)
    }
    BackHandler { if (pad || find) keyboard() else done() }
    LaunchedEffect(draft) {
        snapshotFlow { draft.source to draft.canAutosave }.collectLatest {
            delay(450)
            while (draft.canAutosave) {
                if (draft.flush(folder)) break
                delay(3000)
            }
        }
    }
    val ime = WindowInsets.ime
    val density = androidx.compose.ui.platform.LocalDensity.current
    val navigation = WindowInsets.navigationBars
    KeyboardPosition(field, returning) { returning = false }
    val ink = colors
    val insets = if (pad || returning) WindowInsets.systemBars.union(WindowInsets.displayCutout)
        .only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal) else WindowInsets.safeDrawing
    val size = LocalWindowInfo.current.containerSize
    val inlineMenu = remember(draft) { mutableStateOf(false) }
    val compact = with(density) {
        size.width > 600.dp.roundToPx() && (inlineMenu.value || size.height - ime.getBottom(this) < 200.dp.roundToPx())
    }
    Column(Modifier.fillMaxSize().windowInsetsPadding(insets)) {
        if (!compact) Box(Modifier.centeredWidth(Tokens.measure).padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8)) {
            FileTitle(draft.page.entry)
        }
        AndroidView(
            factory = { field.apply { post { keyboard(true) } } },
            modifier = Modifier.centeredWidth(Tokens.measure).weight(1f).padding(horizontal = Tokens.marginAndroid),
            update = { it.style(ink); it.isEnabled = !draft.finishing },
        )
        if (draft.error != null) SaveError(folder.ui.editing, draft)
        if (find) {
            FindReplace(field, draft.source, keyboard)
        } else {
            Suggestions(folder, draft, field)
            EditorBar(field, draft, pad, inlineMenu.takeIf { compact }, {
                if (pad) keyboard() else {
                    val height = ime.getBottom(density) - navigation.getBottom(density)
                    padHeight = with(density) { height.coerceAtLeast(0).toDp() }
                    returning = false
                    pad = true
                    field.keyboard(false)
                }
            }, { pad = false; find = true }, done)
            if (pad || returning) Gamepad(field, draft, padHeight)
        }
    }
}

@Composable
private fun KeyboardPosition(field: SourceField, returning: Boolean, returned: () -> Unit) {
    val ime = WindowInsets.ime
    val target = WindowInsets.imeAnimationTarget
    val density = androidx.compose.ui.platform.LocalDensity.current
    LaunchedEffect(field) {
        withTimeoutOrNull(1200) {
            snapshotFlow { ime.getBottom(density) }.first { it > 0 && it == target.getBottom(density) }
            withFrameNanos { }
        }
        field.positioning = false
    }
    LaunchedEffect(returning) {
        if (!returning) return@LaunchedEffect
        withTimeoutOrNull(600) {
            snapshotFlow { ime.getBottom(density) }.first { it > 0 && it == target.getBottom(density) }
        }
        returned()
    }
}

@Composable
private fun SaveError(editing: Editing, draft: Draft) {
    val scope = rememberCoroutineScope()
    RejectFeedback(draft.error)
    val conflict = draft.error is VaultException.Conflict
    var asking by remember(conflict) { mutableStateOf(conflict) }
    Column(Modifier.padding(horizontal = Tokens.marginAndroid)) {
        Text(if (conflict) "Changed elsewhere. Your draft is still here." else "Couldn’t save. Your draft is still here.",
            color = colors.danger.readableOn(colors.surface), style = styles.uiSecondary)
        if (conflict) TextButton({ asking = true }, contentPadding = PaddingValues(0.dp)) {
            Text("Resolve", color = colors.textSelected)
        }
        else Row {
            TextButton({ scope.launch { editing.finish(copy = true) } }) { Text("Save a Copy") }
            TextButton({ scope.launch { editing.finish() } }) { Text("Try Again") }
        }
    }
    if (asking) VersionChoices(draft.page.entry.title,
        "Another device changed this note while you were writing. Which version do you want to keep?",
        { asking = false }) { copy -> scope.launch { editing.finish(copy = copy, useOther = !copy) } }
}

@Composable
internal fun VersionChoices(title: String, message: String, dismiss: () -> Unit, choose: (Boolean) -> Unit) {
    AlertDialog(onDismissRequest = dismiss,
        title = { Text("“$title” changed elsewhere") }, text = { Text(message) },
        confirmButton = { TextButton({ choose(true) }) { Text("Keep Both") } },
        dismissButton = {
            Column(horizontalAlignment = Alignment.End) {
                TextButton({ choose(false) }) { Text("Use the Other Version", color = colors.danger.readableOn(colors.surfaceControl)) }
                TextButton(dismiss) { Text("Keep Writing") }
            }
        })
}

@Composable
private fun Suggestions(folder: Folder, draft: Draft, field: SourceField) {
    val path = draft.page.entry.path
    val source = draft.source
    val cursor = draft.start.toUInt()
    val hits by produceState(emptyList<LinkSuggestion>(), source, cursor) {
        value = emptyList()
        if ("[[" in source && draft.start == draft.end) {
            value = withContext(Dispatchers.IO) { folder.catalog.linkSuggestions(path, source, cursor) }
        }
    }
    if (hits.isNotEmpty()) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            hits.forEach { link ->
                SuggestionChip(onClick = {
                    field.applyChange(folder.catalog.acceptLink(path, source, cursor, link.path))
                }, label = {
                    Row {
                        Text(link.label)
                        link.detail?.let { Text(" · $it", color = colors.textMuted) }
                    }
                }, colors = SuggestionChipDefaults.suggestionChipColors(
                    containerColor = colors.surfaceControl, labelColor = colors.text), border = null)
            }
        }
    }
}

@Composable
private fun EditorBar(
    field: SourceField, draft: Draft, pad: Boolean, inlineMenu: MutableState<Boolean>?,
    toggle: () -> Unit, find: () -> Unit, done: () -> Unit,
) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = if (inlineMenu == null) Tokens.fib8 else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
        if (inlineMenu != null) Box(Modifier.widthIn(max = 180.dp)) {
            FileTitle(draft.page.entry, compact = true, maxLines = 1, menuState = inlineMenu)
        }
        Surface(Modifier.weight(1f), shape = CircleShape, shadowElevation = Tokens.fib3,
            color = colors.surfaceControl, contentColor = colors.text) {
            Row {
                Attachments(field, draft)
                Key("bold", "Bold") { field.action(NoteAction.BOLD) }
                Key("italic", "Italic") { field.action(NoteAction.ITALIC) }
                Key("link", "Link") { field.action(NoteAction.WIKI_LINK) }
                Key("undo", "Undo", enabled = field.undoAvailable) { field.onTextContextMenuItem(android.R.id.undo) }
                Key("redo", "Redo", enabled = field.canRedo) { field.onTextContextMenuItem(android.R.id.redo) }
                Key("search", "Find and replace", click = find)
                Key(if (pad) "keyboard" else "gamepad", if (pad) "Keyboard" else "Formatting", click = toggle)
            }
        }
        ConfirmButton("Done", onClick = done)
    }
}

@Composable
fun RowScope.Key(icon: String, label: String, enabled: Boolean = true, click: () -> Unit) {
    Box(Modifier.weight(1f).heightIn(min = Tokens.barAndroid).clickable(enabled = enabled, role = Role.Button, onClick = click),
        contentAlignment = Alignment.Center) { PixelIcon(icon, label, if (enabled) LocalContentColor.current else colors.textFaint) }
}
