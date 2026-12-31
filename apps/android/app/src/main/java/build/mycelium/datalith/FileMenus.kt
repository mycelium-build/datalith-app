package build.mycelium.datalith

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.foundation.text.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*

@Composable
fun CreateButton(includeFolder: Boolean, modifier: Modifier = Modifier) {
    val commands = LocalFiles.current
    if (!commands.folder.writable) {
        FloatingActionButton(onClick = { commands.readOnly() }, modifier = modifier,
            containerColor = colors.surfaceControl, contentColor = colors.textFaint) {
            PixelIcon("plus", "Create · read-only")
        }
        return
    }
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        FloatingActionButton(onClick = { commands.bases.finishCell { open = true } }, containerColor = colors.accent,
            contentColor = colors.textOnAccent) { PixelIcon("plus", "Create") }
        AppMenu(open, { open = false }) {
            CreateOptions("", includeFolder) { open = false }
        }
    }
}

@Composable
private fun CreateOptions(parent: String, includeFolder: Boolean, dismiss: () -> Unit) {
    val files = LocalFiles.current
    @Composable fun item(title: String, icon: String, kind: TextKey) {
        MenuRow(title, icon) { dismiss(); files.dialog = FileCommand.Create(parent, kind) }
    }
    item("Note", "note", TextKey.NEW_NOTE)
    item("Base", "base", TextKey.NEW_BASE)
    item("Todo", "todo", TextKey.NEW_TASKS)
    if (includeFolder) {
        HorizontalDivider()
        item("New Folder", "folder-plus", TextKey.NEW_FOLDER)
    }
}

@Composable
fun FileMenu(entry: Entry, open: Boolean, dismiss: () -> Unit) {
    val files = LocalFiles.current
    val context = LocalContext.current
    val writable = files.folder.writable
    AppMenu(expanded = open, onDismissRequest = dismiss, modifier = Modifier.widthIn(min = 292.dp)) {
        if (writable) {
            Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib8), horizontalArrangement = Arrangement.SpaceEvenly) {
                MenuAction("Rename", "pen") { dismiss(); files.dialog = FileCommand.Rename(entry) }
                MenuAction("Move", "move") { dismiss(); files.dialog = FileCommand.Move(entry) }
                MenuAction("Duplicate", "copy") { dismiss(); files.duplicate(entry) }
            }
            HorizontalDivider()
        }
        if (!entry.folder) {
            MenuRow("Open in a New Tab", "plus") { dismiss(); files.openNew(entry) }
        } else if (writable) {
            Text("Create Here", Modifier.padding(Tokens.fib13), style = styles.caption, color = colors.textMuted)
            CreateOptions(entry.path, true, dismiss)
            HorizontalDivider()
        }
        MenuRow("Copy Path", "folder") { dismiss(); files.copy(context, entry.path) }
        datalithLink(files.folder.name, entry.path)?.let { link ->
            MenuRow("Copy Datalith Link", "link") { dismiss(); files.copy(context, link) }
        }
        if (!entry.folder) MenuRow("Share", "share") { dismiss(); files.share(context, entry) }
        if (writable) {
            HorizontalDivider()
            MenuRow("Delete", "trash") { dismiss(); files.delete(entry) }
        }
    }
}

@Composable
private fun MenuAction(label: String, icon: String, click: () -> Unit) {
    TextButton(onClick = click) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            PixelIcon(icon, tint = colors.text)
            Text(label, style = styles.uiSecondary, color = colors.text)
        }
    }
}

@Composable
fun MenuRow(label: String, icon: String, click: () -> Unit) {
    DropdownMenuItem(text = { Text(label, style = styles.ui) }, onClick = click,
        leadingIcon = { PixelIcon(icon, tint = if (icon == "trash") colors.danger else colors.text) })
}

@Composable
fun FileDialog(files: FileCommands) {
    val close = { files.dialog = null }
    RejectFeedback(files.dialog?.error)
    when (val dialog = files.dialog) {
        is FileCommand.Create -> NameDialog(dialog, when (dialog.kind) {
            TextKey.NEW_NOTE -> "New Note"
            TextKey.NEW_TASKS -> "New Todo"
            TextKey.NEW_BASE -> "New Base"
            else -> "New Folder"
        }, "", close) { files.create(dialog, it) }
        is FileCommand.Rename -> NameDialog(dialog, "Rename", dialog.entry.title, close) {
            files.relocate(dialog.entry, name = it)
        }
        is FileCommand.Move -> Unit
        is FileCommand.Delete -> AlertDialog(onDismissRequest = close,
            title = { Text("Delete “${dialog.entry.title}”?") },
            text = { dialog.error?.let { FileError(it) } },
            confirmButton = { TextButton({ files.delete(dialog.entry, confirmed = true) }) { Text("Delete", color = colors.danger.readableOn(colors.surfaceControl)) } },
            dismissButton = { TextButton(close) { Text("Cancel") } })
        null -> Unit
    }
}

@Composable
fun FileError(message: String) {
    Text(message, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        style = styles.caption, color = colors.danger.readableOn(colors.surfaceControl))
}

@Composable
private fun NameDialog(dialog: FileCommand, title: String, before: String, close: () -> Unit, submit: (String) -> Unit) {
    var input by remember { mutableStateOf(androidx.compose.ui.text.input.TextFieldValue(before,
        selection = androidx.compose.ui.text.TextRange(0, before.length))) }
    val name = input.text
    val focus = remember { FocusRequester() }
    val invalid = invalidNameText(name)
    val error = if (name.isEmpty()) null else invalid ?: dialog.error
    val valid = invalid == null && name != before
    AlertDialog(onDismissRequest = close, title = { Text(title) }, text = {
        LaunchedEffect(Unit) { focus.requestFocus() }
        TextField(input, {
            if (name != it.text) dialog.error = null
            input = it
        }, Modifier.focusRequester(focus), singleLine = true,
            isError = error != null, supportingText = error?.let { { FileError(it) } },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { if (valid) submit(name) }),
            label = { Text("Name") }, shape = MaterialTheme.shapes.medium, colors = findColors(colors.surface))
    }, confirmButton = {
        TextButton(onClick = { submit(name) }, enabled = valid) { Text("Confirm") }
    }, dismissButton = { TextButton(close) { Text("Cancel") } })
}
