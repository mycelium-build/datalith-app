package build.mycelium.datalith

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first

internal data class LinkRequest(val recent: Recent?, val path: String)

private fun Vault.linkTargets(): Map<String, Recent?> {
    val docs = openDocumentation().vault
    val counts = recents.groupingBy { it.name }.eachCount()
    return buildMap {
        put(docs, null)
        for (item in recents) {
            // Duplicate folder names need a stable, opaque key. Never copy a SAF URI.
            val key = if (item.name != docs && counts[item.name] == 1 && !item.name.startsWith("id:"))
                item.name else "id:" + digest(item.tree.toString().toByteArray())
            put(key, item)
        }
    }
}

internal fun Vault.link(entry: Entry): String? {
    if (!entry.openable || name.isEmpty() || ambiguous(entry.path)) return null
    val key = linkTargets().entries.firstOrNull { it.value?.tree == activeTree }?.key ?: return null
    return datalithLink(key, entry.path)
}

@Composable
internal fun BoxScope.LinkRequests(vault: Vault, links: Flow<String>) {
    var confirmation by remember { mutableStateOf<LinkRequest?>(null) }
    LaunchedEffect(vault, links) {
        links.collect { url ->
            vault.cancelRequestedEdit()
            snapshotFlow { vault.foreground && !vault.busy }.first { it }
            val targets = vault.linkTargets()
            when (val link = incomingLink(url, targets.keys.toList())) {
                IncomingLink.Launch -> Unit
                IncomingLink.UnknownVault -> vault.error = text(TextKey.UNKNOWN_VAULT)
                IncomingLink.Invalid -> vault.error = text(TextKey.INVALID_DATALITH_LINK)
                is IncomingLink.OpenNote -> {
                    val request = LinkRequest(targets.getValue(link.vault), link.path)
                    if (vault.creating || vault.composing && vault.editor == null || vault.conflict || vault.saveError) {
                        vault.error = text(TextKey.FINISH_EDITING_FIRST)
                    } else if (vault.editing || request.recent != null && request.recent.tree != vault.activeTree) {
                        confirmation = request
                    } else vault.openLink(request)
                }
            }
        }
    }
    confirmation?.let { request ->
        val cancel = { confirmation = null }
        AlertDialog(onDismissRequest = cancel, title = { Text(text(TextKey.OPEN_LINK)) },
            text = { Text((request.recent?.name ?: text(TextKey.DOCUMENTATION)) + "\n" + request.path) },
            confirmButton = {
                TextButton({ cancel(); vault.openLink(request) }, enabled = !vault.busy) { Text(text(TextKey.OPEN_LINK)) }
            }, dismissButton = { TextButton(cancel) { Text(text(TextKey.CANCEL)) } })
    }
    if (vault.copiedLink > 0) {
        LaunchedEffect(vault.copiedLink) {
            delay(4000)
            vault.copiedLink = 0
        }
        Snackbar(Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(Tokens.space4)
            .semantics { liveRegion = LiveRegionMode.Polite }) { Text(text(TextKey.LINK_COPIED)) }
    }
}
