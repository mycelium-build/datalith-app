package build.mycelium.datalith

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
fun Recovery(vault: Vault, open: () -> Unit) {
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) {
        if (it != null && vault.draft != null) vault.export(it, null)
    }
    val paths = vault.pending
    var shown by remember(vault.activeTree, vault.notice) { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(paths) { if (paths.isEmpty()) shown = emptyList() }
    val active = vault.draft
    when {
        vault.error != null -> Unit
        vault.lostAccess -> AlertDialog(onDismissRequest = { vault.lostAccess = false },
            text = { Text(text(TextKey.LOST_ACCESS)) }, confirmButton = {
                TextButton({ vault.lostAccess = false; open() }) { Text(text(TextKey.PICK_AGAIN)) }
            }, dismissButton = {
                TextButton({ vault.lostAccess = false }) { Text(text(TextKey.CLOSE)) }
            })
        (vault.conflict || vault.saveError) && active != null -> AlertDialog(onDismissRequest = {},
            text = { Text(text(if (vault.conflict) TextKey.CONFLICT else TextKey.UNAVAILABLE) + "\n" + active.path) },
            confirmButton = {
                Column {
                    if (!vault.conflict) TextButton({ vault.saveError = false }) { Text(text(TextKey.KEEP_EDITING)) }
                    TextButton({ vault.resolveConflict(true) }, enabled = !vault.busy && !vault.readOnly) {
                        Text(text(TextKey.KEEP_COPY))
                    }
                    TextButton({ vault.resolveConflict(false) }, enabled = !vault.busy) { Text(text(TextKey.RELOAD)) }
                    TextButton({ export.launch(active.path.substringAfterLast('/')) }, enabled = !vault.busy) {
                        Text(text(TextKey.EXPORT_DRAFT))
                    }
                    val discard = confirmDiscard({ true }) { vault.endInput(); vault.refreshIndex() }
                    TextButton(discard, enabled = !vault.busy) { Text(text(TextKey.DISCARD)) }
                }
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
fun RecoveryMenu(vault: Vault) {
    if (vault.undoOptions.isEmpty() && vault.recoveryCopies.isEmpty()) return
    var showing by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf<RecoveryCopy?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        if (uri != null) selected?.let { vault.export(uri, it) }
        selected = null
    }
    val label = if (vault.undoOptions.isEmpty()) TextKey.RECOVERY_COPIES else TextKey.UNDO_OPTIONS
    TextButton({ showing = true }, colors = neutralButtonColors(), enabled = !vault.busy && !vault.composing) {
        Pixel("undo")
        Spacer(Modifier.width(Tokens.space2))
        Text(text(label))
    }
    if (showing) AlertDialog(onDismissRequest = { showing = false },
        title = { Text(text(label)) }, text = {
            LazyColumn {
                items(vault.undoOptions, key = { it.id }) { item ->
                    val obstacle = item.occupiedPath?.let { text(TextKey.OCCUPIED_PATH) + it }
                        ?: item.missingParent?.let { text(TextKey.MISSING_PARENT) + it }
                    ListItem(onClick = { showing = false; vault.undoDelete(item) },
                        leadingContent = { Pixel("undo") },
                        supportingContent = { if (obstacle != null) Text(obstacle) }) { Text(item.path) }
                }
                if (vault.recoveryCopies.isNotEmpty()) item { Text(text(TextKey.RECOVERY_COPIES)) }
                items(vault.recoveryCopies) { copy ->
                    ListItem(onClick = {
                        selected = copy
                        export.launch(copy.originalPath.substringAfterLast('/'))
                    }, leadingContent = { Pixel("download") }) { Text(copy.originalPath) }
                }
            }
        }, confirmButton = { TextButton({ showing = false }) { Text(text(TextKey.CLOSE)) } })
}
