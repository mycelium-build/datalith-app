package build.mycelium.datalith

import android.graphics.BitmapFactory
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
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
fun DatalithApp(lifecycle: Lifecycle) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val vault = remember { Vault(context, scope) }
    DisposableEffect(vault) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) vault.refreshIndex()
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
        MaterialExpressiveTheme(colorScheme = colorScheme(), motionScheme = MotionScheme.standard()) {
            Surface(Modifier.fillMaxSize()) {
                ProvideTextStyle(fonts.body()) {
                    if (vault.name.isEmpty()) Home(vault, open) else Workspace(vault, open)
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
private fun Workspace(vault: Vault, open: () -> Unit) {
    val drawer = rememberDrawerState(if (vault.showFiles) DrawerValue.Open else DrawerValue.Closed)
    var settings by remember { mutableStateOf(false) }
    LaunchedEffect(vault.showFiles) {
        if (vault.showFiles && !drawer.isOpen) drawer.open()
        if (!vault.showFiles && !drawer.isClosed) drawer.close()
    }
    LaunchedEffect(drawer) {
        snapshotFlow { drawer.currentValue }.collect { vault.showFiles = it == DrawerValue.Open }
    }
    if (settings) {
        Settings { settings = false }
        return
    }
    PredictiveBackHandler(enabled = !drawer.isOpen && !vault.editing && !vault.adding && !vault.searching) { progress ->
        progress.collect {}
        vault.close()
    }
    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = !vault.editing && !vault.adding && !vault.searching,
        drawerContent = {
            ModalDrawerSheet(drawer, Modifier.fillMaxWidth(0.87f), drawerContainerColor = rgba(colors().surface)) {
                Files(vault, open) { settings = true }
            }
        },
    ) {
        key(vault.current?.path) { Document(vault) }
    }

}

@Composable
private fun Home(vault: Vault, open: () -> Unit) {
    val fonts = LocalFonts.current
    val context = LocalContext.current
    val assets = context.assets
    val logo = remember { assets.open("logo/stable/datalith.png").use { BitmapFactory.decodeStream(it).asImageBitmap() } }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = Tokens.measure).fillMaxWidth().verticalScroll(rememberScrollState())
            .heightIn(min = maxHeight).padding(Tokens.space4 + Tokens.space1),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Spacer(Modifier.weight(1f).heightIn(min = Tokens.space6))
            Image(logo, null, Modifier.size(Tokens.space12 * 2))
            Spacer(Modifier.height(Tokens.space4))
            Title(text(TextKey.APP_NAME))
            Spacer(Modifier.weight(1f).heightIn(min = Tokens.space8))
            VaultChoices(vault, open)
            TextButton(vault::documentation, Modifier.fillMaxWidth(), shape = RectangleShape,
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
        Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
            .semantics { selected = vault.readOnly }
            .clickable { close(); if (!vault.readOnly) vault.documentation() },
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.space3)) {
            Pixel("book")
            Text(text(TextKey.DOCUMENTATION), Modifier.weight(1f), style = fonts.body())
            if (vault.readOnly) Pixel("check", Tokens.iconSm, rgba(colors().accent))
        }
        Spacer(Modifier.height(Tokens.space4))
    }
    if (vault.recents.isNotEmpty()) {
        Text(text(TextKey.RECENTS), Modifier.fillMaxWidth(), style = fonts.body(20, bold = true))
        vault.recents.forEach { recent ->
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
                } else IconButton({ vault.remove(recent) }, Modifier.named(TextKey.REMOVE)) { Pixel("close", Tokens.iconSm) }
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
                TextButton({ confirming = false; close() }, colors = neutralButtonColors()) { Text(text(TextKey.DISCARD)) }
            },
            dismissButton = {
                TextButton(keep, colors = neutralButtonColors()) { Text(text(TextKey.KEEP_EDITING)) }
            })
    }
    return { if (changed()) confirming = true else close() }
}
