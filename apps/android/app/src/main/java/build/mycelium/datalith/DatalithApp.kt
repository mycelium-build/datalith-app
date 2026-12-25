package build.mycelium.datalith

import android.graphics.BitmapFactory
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.lifecycle.Lifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.lifecycle.LifecycleEventObserver
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import build.mycelium.datalith.core.*
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback

@Composable
fun DatalithApp(lifecycle: Lifecycle, links: kotlinx.coroutines.flow.Flow<String> = kotlinx.coroutines.flow.emptyFlow(),
    launchLink: Boolean = false) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val vault = remember { Vault(context, scope) }
    LaunchedEffect(context) { withContext(Dispatchers.IO) { ShareJournal.cleanInterrupted(context) } }
    LaunchedEffect(context) {
        val migrated = withContext(Dispatchers.IO) { runCatching { DraftFile.migrate(context) } }
        if (migrated.isFailure) vault.error = text(TextKey.UNAVAILABLE)
    }
    DisposableEffect(vault) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) vault.resume(launchLink)
            if (event == Lifecycle.Event.ON_PAUSE) vault.pause()
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            vault.close()
        }
    }
    val fonts = remember { Fonts(context) }
    LaunchedEffect(fonts.error) {
        fonts.error?.let {
            vault.error = it
            fonts.error = null
        }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) vault.open(uri)
    }
    val open = { picker.launch(null) }
    CompositionLocalProvider(LocalFonts provides fonts) {
        AppTheme(vault.preferences) {
            Surface(Modifier.fillMaxSize().pointerInput(vault) {
                try {
                    awaitPointerEventScope {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            vault.touching = event.changes.any { it.pressed }
                            if (!vault.touching) vault.interaction()
                        }
                    }
                } finally {
                    vault.touching = false
                }
            }) {
                ProvideTextStyle(fonts.body()) {
                    if (vault.loadingFolder || vault.name.isEmpty() && vault.busy) Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(text(TextKey.LOADING))
                            if (vault.loadingFolder) {
                                androidx.activity.compose.BackHandler { vault.cancelOpening() }
                                TextButton(vault::cancelOpening) { Text(text(TextKey.CANCEL)) }
                            }
                        }
                    } else if (vault.name.isEmpty()) Home(vault, open)
                    else key(vault.activeTree) { Workspace(vault, open) }
                    if (vault.cacheWaiting && !vault.previewing) {
                        Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
                            Surface(color = rgba(colors().surfaceBar)) {
                                Text(text(TextKey.STILL_LOADING), Modifier.padding(Tokens.space3))
                            }
                        }
                    }
                    Recovery(vault)
                    var interrupted by remember { mutableStateOf(ShareJournal.pendingIds(context)) }
                    interrupted.firstOrNull()?.let { id ->
                        key(id) {
                            ShareSheet(null, id) {
                                interrupted = interrupted.drop(1)
                                if (interrupted.isEmpty()) vault.resume()
                            }
                        }
                    }
                    Box(Modifier.fillMaxSize()) { LinkRequests(vault, links) }
                    PreferenceNotice(vault.preferences)
                }
                val feedback = LocalHapticFeedback.current
                LaunchedEffect(vault.failedSave) {
                    if (vault.failedSave > 0) feedback.performHapticFeedback(HapticFeedbackType.Reject)
                }
                vault.error?.let { message ->
                    AlertDialog(onDismissRequest = { vault.error = null }, text = { Text(message) },
                        confirmButton = { TextButton({ vault.error = null }, colors = neutralButtonColors()) { Text(text(TextKey.CLOSE)) } })
                }
            }
        }
    }
}

@Composable
internal fun Workspace(vault: Vault, open: () -> Unit) {
    val fileState = rememberLazyListState()
    if (vault.settings) {
        Settings(vault.preferences, if (vault.themes) TextKey.THEMES else TextKey.SETTINGS) {
            vault.settings = false
            vault.themes = false
        }
        return
    }
    WorkspaceCommands(vault, open)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth.value >= 840
        LaunchedEffect(wide) { if (wide) vault.showFiles = false }
        PredictiveBackHandler(enabled = (wide || !vault.showFiles) && !vault.composing && !vault.searching) { progress ->
            vault.cancelRequestedEdit()
            progress.collect {}
            vault.home()
        }
        // The same editor owns focus across a new note's change of path.
        val editor = vault.editor
        val path = if (editor == null) vault.current?.path else remember(editor) { vault.current?.path }
        val document = @Composable { key(path, vault.page) { Document(vault, wide, open) } }
        if (wide) {
            val filesWidth = minOf(Tokens.measure / 2, maxWidth * .35f)
            Row(Modifier.fillMaxSize()) {
                Box(Modifier.width(filesWidth).safeDrawingPadding()) {
                    if (vault.searching) Search(vault, true)
                    else Files(vault, open, fileState, true) { vault.settings = true }
                }
                VerticalDivider()
                Box(Modifier.weight(1f), contentAlignment = Alignment.TopCenter) {
                    Box(Modifier.widthIn(max = Tokens.measure)) { document() }
                }
            }
        } else FileDrawer(vault, files = {
            Files(vault, open, fileState, vault.showFiles) { vault.settings = true }
        }, page = document)
    }
}

@Composable
internal fun DatalithMark(modifier: Modifier) {
    val assets = LocalContext.current.assets
    val logo = remember(assets) {
        assets.open("logo/stable/datalith.png").use { BitmapFactory.decodeStream(it).asImageBitmap() }
    }
    Image(logo, null, modifier, filterQuality = androidx.compose.ui.graphics.FilterQuality.None)
}

@Composable
private fun Home(vault: Vault, open: () -> Unit) {
    WorkspaceCommands(vault, open)
    val fonts = LocalFonts.current
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = Tokens.measure).fillMaxWidth().verticalScroll(rememberScrollState())
            .heightIn(min = maxHeight).padding(Tokens.space4 + Tokens.space1),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Spacer(Modifier.weight(1f).heightIn(min = Tokens.space6))
            DatalithMark(Modifier.size(Tokens.space12 * 2))
            Spacer(Modifier.height(Tokens.space4))
            Title(text(TextKey.APP_NAME))
            Spacer(Modifier.weight(1f).heightIn(min = Tokens.space8))
            VaultChoices(vault, open)
            TextButton({ vault.documentation() }, Modifier.fillMaxWidth(), shape = RectangleShape,
                colors = neutralButtonColors()) {
                Pixel("book")
                Spacer(Modifier.width(Tokens.space2))
                Text(text(TextKey.OPEN_DOCUMENTATION), style = fonts.body(bold = true))
            }
        }
    }
}

fun Modifier.named(key: TextKey) = semantics { contentDescription = text(key) }

@Composable
fun neutralButtonColors() = ButtonDefaults.textButtonColors(contentColor = rgba(colors().text))

@Composable
fun ColumnScope.VaultChoices(vault: Vault, open: () -> Unit, switching: Boolean = false, close: () -> Unit = {}) {
    val context = LocalContext.current
    val fonts = LocalFonts.current
    if (switching) {
        val documentation = vault.activeTree == null && vault.name.isNotEmpty()
        Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
            .semantics { selected = documentation }
            .clickable { close(); if (!documentation) vault.documentation() },
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.space3)) {
            Pixel("book")
            Text(text(TextKey.DOCUMENTATION), Modifier.weight(1f), style = fonts.body())
            if (documentation) Pixel("check", Tokens.iconSm, rgba(colors().accent))
        }
        Spacer(Modifier.height(Tokens.space4))
    }
    if (vault.recents.isNotEmpty()) {
        Text(text(TextKey.RECENTS), Modifier.fillMaxWidth(), style = fonts.body(20, bold = true))
        vault.recents.take(10).forEach { recent ->
            val active = recent.tree == vault.activeTree
            Row(Modifier.heightIn(min = Tokens.space12 + Tokens.space6), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f).semantics { selected = active }
                    .clickable { close(); if (!active) vault.open(recent.tree) }.padding(vertical = Tokens.space3),
                    verticalAlignment = Alignment.CenterVertically) {
                    Pixel("folder", Tokens.iconLg)
                    Column(Modifier.padding(start = Tokens.space3)) {
                        Text(recent.name, style = fonts.body(bold = true))
                        val provider = remember(context, recent.tree.authority) {
                            val packages = context.packageManager
                            recent.tree.authority?.let { packages.resolveContentProvider(it, 0) }
                                ?.loadLabel(packages)?.toString()
                        }
                        Text(provider ?: text(TextKey.FILES), style = fonts.body(14), color = rgba(colors().textMuted))
                    }
                }
                if (active) {
                    Box(Modifier.size(Tokens.rowAndroid), contentAlignment = Alignment.Center) {
                        Pixel("check", Tokens.iconSm, rgba(colors().accent))
                    }
                }
                var confirming by remember(recent) { mutableStateOf(false) }
                val action = if (active) TextKey.CLOSE_AND_REMOVE else TextKey.REMOVE
                IconButton({ if (active) confirming = true else vault.remove(recent) }, Modifier.named(action)) {
                    Pixel("close", Tokens.iconSm)
                }
                if (active && confirming) {
                    val cancel = { confirming = false }
                    AlertDialog(onDismissRequest = cancel, title = { Text(text(action)) }, text = { Text(recent.name) },
                        confirmButton = {
                            TextButton({
                                cancel()
                                close()
                                vault.remove(recent)
                            }, enabled = !vault.busy && !vault.composing, colors = destructiveButtonColors()) {
                                Text(text(action))
                            }
                        },
                        dismissButton = { TextButton(cancel) { Text(text(TextKey.CANCEL)) } })
                }
            }
            HorizontalDivider(color = rgba(colors().hairline))
        }
        Spacer(Modifier.height(Tokens.space8))
    }
    if (switching) Spacer(Modifier.weight(1f))
    Button({ close(); open() }, Modifier.fillMaxWidth().heightIn(min = Tokens.space12 + Tokens.space2), shape = RectangleShape) {
        Pixel("folder")
        Spacer(Modifier.width(Tokens.space2))
        Text(text(TextKey.OPEN_FOLDER), style = fonts.body(18, bold = true))
    }
}

@Composable
fun confirmDiscard(changed: () -> Boolean, close: () -> Unit): () -> Unit {
    var confirming by remember { mutableStateOf(false) }
    if (confirming) {
        val keep = { confirming = false }
        AlertDialog(onDismissRequest = keep, title = { Text(text(TextKey.DISCARD_CHANGES)) },
            confirmButton = {
                TextButton({ confirming = false; close() }, colors = destructiveButtonColors()) { Text(text(TextKey.DISCARD)) }
            },
            dismissButton = {
                TextButton(keep, colors = neutralButtonColors()) { Text(text(TextKey.KEEP_EDITING)) }
            })
    }
    return { if (changed()) confirming = true else close() }
}
