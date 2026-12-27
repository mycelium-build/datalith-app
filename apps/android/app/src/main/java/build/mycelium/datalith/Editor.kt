package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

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
    val keyboard = { pad = false; find = false; field.keyboard(true) }
    BackHandler { if (pad || find) keyboard() else done() }
    LaunchedEffect(draft) {
        snapshotFlow { draft.source }.collect {
            delay(300)
            if (draft.error == null && !draft.finishing) draft.flush(folder)
        }
    }
    val ink = colors
    Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
        Box(Modifier.padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8)) {
            FileTitle(draft.page.entry)
        }
        AndroidView(
            factory = { field.apply { post { keyboard(true) } } },
            modifier = Modifier.fillMaxWidth().weight(1f).padding(horizontal = Tokens.marginAndroid),
            update = { it.style(ink); it.isEnabled = !draft.finishing },
        )
        if (find) {
            FindReplace(field, draft.source, keyboard)
        } else {
            Suggestions(folder, draft, field)
            EditorBar(field, draft, pad, {
                pad = !pad
                field.keyboard(!pad)
            }, { pad = false; find = true }, done)
            if (pad) Gamepad(field, draft)
        }
    }
    draft.error?.let { message ->
        AlertDialog(onDismissRequest = { draft.error = null }, text = { Text(message) },
            confirmButton = {
                TextButton(onClick = { scope.launch { folder.ui.editing.finish(copy = true) } }) { Text("Save a copy") }
            },
            dismissButton = { TextButton({ draft.error = null }) { Text("Keep editing") } },
        )
    }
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
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Tokens.fib8)) {
            hits.forEach { link ->
                TextButton(onClick = {
                    field.applyChange(folder.catalog.acceptLink(path, source, cursor, link.path))
                }) { Text(link.detail?.let { link.label + " · " + it } ?: link.label) }
            }
        }
    }
}

@Composable
private fun EditorBar(field: SourceField, draft: Draft, pad: Boolean, toggle: () -> Unit, find: () -> Unit, done: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
        Surface(Modifier.weight(1f), shape = CircleShape, shadowElevation = Tokens.fib3,
            color = colors.surfaceControl, contentColor = colors.text) {
            Row {
                Attachments(field, draft)
                Key("bold", "Bold") { field.action(NoteAction.BOLD) }
                Key("italic", "Italic") { field.action(NoteAction.ITALIC) }
                Key("link", "Link") { field.action(NoteAction.WIKI_LINK) }
                Key("undo", "Undo") { field.onTextContextMenuItem(android.R.id.undo) }
                Key("redo", "Redo", enabled = field.canRedo) { field.onTextContextMenuItem(android.R.id.redo) }
                Key("search", "Find and replace", click = find)
                Key(if (pad) "keyboard" else "gamepad", if (pad) "Keyboard" else "Formatting", click = toggle)
            }
        }
        FilledIconButton(onClick = done, modifier = Modifier.size(Tokens.barAndroid)) { PixelIcon("check", "Done") }
    }
}

@Composable
fun RowScope.Key(icon: String, label: String, enabled: Boolean = true, click: () -> Unit) {
    Box(Modifier.weight(1f).heightIn(min = Tokens.barAndroid).clickable(enabled = enabled, role = Role.Button, onClick = click),
        contentAlignment = Alignment.Center) { PixelIcon(icon, label, if (enabled) LocalContentColor.current else colors.textFaint) }
}
