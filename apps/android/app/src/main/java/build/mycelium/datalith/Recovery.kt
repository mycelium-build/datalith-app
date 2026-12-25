package build.mycelium.datalith

import android.net.Uri
import android.provider.DocumentsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import build.mycelium.datalith.core.*

@Composable
fun Recovery(vault: Vault) {
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) {
        if (it != null && vault.draft != null) vault.export(it, null)
    }
    val paths = vault.pending
    var shown by remember(vault.activeTree, vault.notice) { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(paths) { if (paths.isEmpty()) shown = emptyList() }
    val active = vault.draft
    val cell = active?.input == Input.CELL
    when {
        vault.error != null -> Unit
        vault.lostAccess != null -> OfflineDialog(vault, requireNotNull(vault.lostAccess), null)
        vault.removing != null -> vault.removing?.let { OfflineDialog(vault, it.tree, it) }
        active != null && (vault.conflict || vault.saveError || cell && vault.cell == null) -> AlertDialog(onDismissRequest = vault::homeKeepingDraft,
            text = {
                val reason = when {
                    cell && vault.saveError -> TextKey.READ_ONLY_CELL
                    cell -> TextKey.UNSAVED_CELL
                    vault.restoredDraft -> TextKey.RESTORED_DRAFT
                    vault.conflict -> TextKey.CONFLICT
                    else -> TextKey.SAVE_FAILED
                }
                val detail = when {
                    cell -> listOfNotNull(active.path, active.property, active.value).joinToString("\n\n")
                    active.queued.isNotEmpty() -> (listOf(active.path) + active.queued + active.value).joinToString("\n")
                    else -> active.path
                }
                Text(text(reason) + "\n" + detail, Modifier.verticalScroll(rememberScrollState()))
            },
            confirmButton = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    if (!cell) {
                        if (!vault.conflict) TextButton({ vault.saveError = false }, colors = neutralButtonColors()) { Text(text(TextKey.KEEP_EDITING)) }
                        TextButton({ vault.resolveConflict(true) }, enabled = !vault.busy && !vault.readOnly) {
                            Text(text(TextKey.KEEP_COPY))
                        }
                        TextButton({ vault.resolveConflict(false) }, colors = neutralButtonColors(), enabled = !vault.busy) { Text(text(TextKey.RELOAD)) }
                    }
                    TextButton({ export.launch(active.path.substringAfterLast('/')) }, colors = neutralButtonColors(), enabled = !vault.busy) {
                        Text(text(TextKey.EXPORT_DRAFT))
                    }
                    TextButton(vault::homeKeepingDraft, colors = neutralButtonColors(), enabled = !vault.busy) {
                        Text(text(TextKey.HOME))
                    }
                    val discard = confirmDiscard({ true }, vault::discardConflict)
                    HorizontalDivider(Modifier.padding(vertical = Tokens.space2))
                    TextButton(discard, colors = destructiveButtonColors(), enabled = !vault.busy) { Text(text(TextKey.DISCARD)) }
                }
            })
        vault.creationError != null && (!vault.composing || vault.editing) -> AlertDialog(onDismissRequest = vault::recoverCreation,
            text = { Text(vault.creationError.orEmpty()) },
            confirmButton = {
                TextButton(vault::recoverCreation, enabled = !vault.busy) { Text(text(TextKey.KEEP_EDITING)) }
            })
        paths.isNotEmpty() && paths != shown && !vault.busy -> {
            val acknowledge = { shown = paths; vault.acknowledge(paths) }
            AlertDialog(onDismissRequest = acknowledge,
                text = { Text((listOf(text(TextKey.PARTIAL_FAILURE)) + paths).joinToString("\n"),
                    Modifier.verticalScroll(rememberScrollState())) },
                confirmButton = { TextButton(acknowledge) { Text(text(TextKey.CLOSE)) } })
        }
    }
}

@Composable
fun RecoveryMenu(vault: Vault, close: () -> Unit) {
    if (vault.undoOptions.isEmpty() && vault.recoveryCopies.isEmpty()) return
    var selected by remember { mutableStateOf<RecoveryCopy?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) selected?.let { vault.export(uri, it) }
        selected = null
    }
    val label = if (vault.undoOptions.isEmpty()) TextKey.RECOVERY_COPIES else TextKey.UNDO_OPTIONS
    AlertDialog(onDismissRequest = close,
        title = { Text(text(label)) }, text = {
            LazyColumn {
                items(vault.undoOptions, key = { it.id }) { item ->
                    val obstacle = item.occupiedPath?.let { text(TextKey.OCCUPIED_PATH) + it }
                        ?: item.missingParent?.let { text(TextKey.MISSING_PARENT) + it }
                    ListItem(onClick = { close(); vault.undoDelete(item) },
                        leadingContent = { Pixel("undo") },
                        supportingContent = { if (obstacle != null) Text(obstacle) }) { Text(item.path) }
                }
                if (vault.recoveryCopies.isNotEmpty()) item { Text(text(TextKey.RECOVERY_COPIES)) }
                items(vault.recoveryCopies) { copy ->
                    ListItem(onClick = {
                        selected = copy
                        export.launch(copy.exportName())
                    }, leadingContent = { Pixel("download") }) { Text(copy.originalPath) }
                }
            }
        }, confirmButton = { TextButton(close, colors = neutralButtonColors()) { Text(text(TextKey.CLOSE)) } })
}

internal data class Offline(val tree: Uri, val drafts: List<Draft>, val copies: List<RecoveryCopy>, val failed: Boolean) {
    val draft get() = drafts.firstOrNull()
}

internal fun sameTree(original: Uri, chosen: Uri) = chosen.scheme == original.scheme &&
    chosen.authority == original.authority && DocumentsContract.isTreeUri(chosen) &&
    DocumentsContract.getTreeDocumentId(chosen) == DocumentsContract.getTreeDocumentId(original)

private fun location(tree: Uri) = tree.authority + "\n" + DocumentsContract.getTreeDocumentId(tree)

@Composable
private fun OfflineDialog(vault: Vault, tree: Uri, removing: Recent?) = key(tree, removing) {
    var data by remember { mutableStateOf<Offline?>(null) }

    var chosen by remember { mutableStateOf<Uri?>(null) }
    var selectedDraft by remember { mutableStateOf<Draft?>(null) }
    var selected by remember { mutableStateOf<RecoveryCopy?>(null) }
    LaunchedEffect(tree) {
        data = vault.offline(tree)
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) {
        chosen = it
        if (it == null) vault.lostAccess = null
    }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) {
        if (it != null && data?.tree == tree) vault.export(it, selected, selectedDraft)
        selected = null
        selectedDraft = null
    }
    val dismiss = { vault.lostAccess = null; vault.removing = null }
    AlertDialog(onDismissRequest = dismiss,
        title = { Text(text(if (removing == null) TextKey.LOST_ACCESS else TextKey.REMOVE)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (removing != null) Text(text(TextKey.EXPORT_BEFORE_REMOVAL))
                Text(location(tree))
                chosen?.let {
                    Text(text(TextKey.PICK_AGAIN), style = LocalFonts.current.body(bold = true))
                    Text(location(it))
                    if (!sameTree(tree, it)) Text(text(TextKey.UNAVAILABLE))
                }
                if (data?.failed == true) Text(text(TextKey.UNAVAILABLE))
                data?.drafts?.forEach { draft ->
                    Text(draft.path)
                    TextButton({
                        selectedDraft = draft
                        export.launch(draft.path.substringAfterLast('/'))
                    }, colors = neutralButtonColors()) {
                        Text(text(TextKey.EXPORT_DRAFT))
                    }
                }
                if (!data?.copies.isNullOrEmpty()) Text(text(TextKey.RECOVERY_COPIES))
                data?.copies?.forEach { copy ->
                    TextButton({
                        selected = copy
                        export.launch(copy.exportName())
                    }, colors = neutralButtonColors()) {
                        Pixel("download")
                        Text(copy.originalPath)
                    }
                }
            }
        },
        confirmButton = {
            val result = chosen
            when {
                removing != null -> TextButton({ vault.forget(removing) }, colors = destructiveButtonColors(), enabled = !vault.busy && data?.failed == false) {
                    Text(text(TextKey.REMOVE))
                }
                result != null && sameTree(tree, result) -> TextButton({ vault.reconnect(result) }, enabled = !vault.busy) {
                    Text(text(TextKey.RECONNECT))
                }
                else -> TextButton({ chosen = null; picker.launch(tree) }) { Text(text(TextKey.PICK_AGAIN)) }
            }
        },
        dismissButton = { TextButton(dismiss, colors = neutralButtonColors()) { Text(text(TextKey.CLOSE)) } })
}


private fun RecoveryCopy.exportName() =
    originalPath.substringAfterLast('/') + if (java.io.File(backupPath).isDirectory) ".zip" else ""
