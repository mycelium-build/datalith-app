package build.mycelium.datalith.native.parity

import android.view.Window
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.ClipDraft
import build.mycelium.datalith.core.ClipVault
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.clipView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.ClipModel
import build.mycelium.datalith.native.shell.AdaptiveSheet
import build.mycelium.datalith.native.theme.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay

// The share-in surface (§11, decision 15): it runs outside the app's core, in its own activity, so
// it is no catalog surface and no walk step. Its words are the core's (`clip_view`); this file
// draws its form, as the iOS share extension's Clip.swift does.

/**
 * The clip sheet of [vm] for [clip], then its confirmation. [open] opens the saved note in the
 * app, [openApp] the app, [close] leaves; [window] is the activity's, which the confirmation turns
 * into a bar at the bottom.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ClipScreen(
    vm: ClipModel,
    clip: ClipDraft,
    locale: String,
    window: Window,
    open: (vault: ClipVault, path: String) -> Unit,
    openApp: () -> Unit,
    close: () -> Unit,
) {
    val words =
        remember(vm.vault, vm.folder, vm.saved) {
            clipView(locale, (vm.saved?.first ?: vm.vault)?.name.orEmpty(), vm.folder)
        }
    val saved = vm.saved
    if (saved != null) {
        SideEffect {
            window.setGravity(android.view.Gravity.BOTTOM)
            window.setLayout(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
            )
            window.addFlags(android.view.WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL)
        }
        val (vault, path) = saved
        // A confirmation like a toast: 8 s with its action, then the clip closes.
        LaunchedEffect(saved) {
            delay(8000)
            close()
        }
        Row(
            Modifier.fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .background(colors.bg)
                .padding(horizontal = 12.dp, vertical = 6.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(words.saved, Modifier.weight(1f), color = colors.fg)
            TextButton(onClick = { open(vault, path) }) { Text(words.open) }
        }
        return
    }
    var picking by rememberSaveable { mutableStateOf(false) }
    var title by
        rememberSaveable(stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue(clip.title, TextRange(0, clip.title.length)))
        }
    AdaptiveSheet(
        onDismissRequest = { if (!vm.saving) close() },
        sheetState =
            rememberModalBottomSheetState(
                skipPartiallyExpanded = true,
                confirmValueChange = { !vm.saving || it != SheetValue.Hidden },
            ),
    ) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (picking) {
                ClipDestination(vm, locale) { picking = false }
                BackHandler { picking = false }
            } else {
                Text(words.title, fontFamily = pixel, fontSize = 20.sp)
                val vaults = vm.vaults
                if (vaults == null) {
                    LinearProgressIndicator()
                } else if (vm.vault == null) {
                    Text(words.noVault)
                    TextButton(onClick = openApp) { Text(words.openApp) }
                } else {
                    OutlinedTextField(
                        title,
                        { title = it },
                        Modifier.fillMaxWidth(),
                        singleLine = true,
                        label = { Text(words.nameLabel) },
                        enabled = !vm.saving,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { vm.save(title.text, clip) }),
                    )
                    Text(clip.body, maxLines = 4, overflow = TextOverflow.Ellipsis, color = colors.muted)
                    TextButton(onClick = { picking = true }, enabled = !vm.saving) {
                        Text(words.destination)
                    }
                    // Back, a swipe or the scrim cancel too (spec §5.10).
                    Row(Modifier.align(Alignment.End)) {
                        TextButton(onClick = close, enabled = !vm.saving) { Text(words.cancel) }
                        TextButton(
                            onClick = { vm.save(title.text, clip) },
                            enabled = !vm.saving && title.text.isNotBlank(),
                        ) {
                            Text(words.save)
                        }
                    }
                }
            }
            vm.failure?.let {
                Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = colors.danger)
            }
        }
    }
}

@Composable
private fun ClipDestination(vm: ClipModel, locale: String, done: () -> Unit) {
    val initial = vm.vault ?: return
    var selected by remember { mutableStateOf(initial) }
    var expanded by remember { mutableStateOf(false) }
    val words = remember(selected) { clipView(locale, selected.name, "") }
    var folders by remember(selected) { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(selected) {
        try {
            folders = vm.folders(selected)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            vm.fail(e)
        }
    }
    Box {
        TextButton(onClick = { expanded = true }) { Text(words.vaultMenu) }
        DropdownMenu(expanded, { expanded = false }) {
            vm.vaults.orEmpty().forEach { v ->
                DropdownMenuItem(
                    text = { Text(v.name) },
                    onClick = {
                        selected = v
                        expanded = false
                    },
                )
            }
        }
    }
    var creating by rememberSaveable(selected.grant) { mutableStateOf(false) }
    var folderPath by rememberSaveable(selected.grant) { mutableStateOf("") }
    if (creating) {
        OutlinedTextField(
            folderPath,
            { folderPath = it },
            Modifier.fillMaxWidth(),
            label = { Text(words.folderLabel) },
            singleLine = true,
        )
        val valid =
            folderPath.split('/').all { it.isNotBlank() && !it.startsWith('.') && '\\' !in it }
        TextButton(
            onClick = {
                vm.select(selected, folderPath.trim())
                done()
            },
            enabled = valid,
        ) {
            Text(words.useFolder)
        }
    } else {
        TextButton(onClick = { creating = true }) { Text(words.newFolder) }
    }
    for (folder in folders) {
        FolderRow(folder.ifEmpty { selected.name }) {
            vm.select(selected, folder)
            done()
        }
    }
}

/** A folder the clip can go to. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FolderRow(label: String, tint: Color = colors.fg, click: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().combinedClickable(onClick = click).heightIn(min = 52.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(IconId.FOLDER.drawable, tint = tint)
        Text(label, color = tint, fontSize = 16.sp)
    }
}
