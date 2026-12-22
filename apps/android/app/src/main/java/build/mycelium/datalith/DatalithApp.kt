package build.mycelium.datalith

import android.graphics.BitmapFactory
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
import build.mycelium.datalith.core.*
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback

@Composable
fun DatalithApp() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val vault = remember { Vault(context, scope) }
    val fonts = remember { Fonts(context) }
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
                        confirmButton = { TextButton({ vault.error = null }) { Text(text(TextKey.CLOSE)) } })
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
    PredictiveBackHandler(!drawer.isOpen && (vault.editing || vault.hasHistory)) { progress ->
        progress.collect {}
        if (vault.editing) vault.editing = false else vault.previous()
    }
    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = !vault.editing,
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
            Text(text(TextKey.APP_NAME), style = fonts.title(brand = true))
            Spacer(Modifier.weight(1f).heightIn(min = Tokens.space8))
            if (vault.recents.isNotEmpty()) {
                Text(text(TextKey.RECENTS), Modifier.fillMaxWidth(), style = fonts.body(20, bold = true))
                vault.recents.forEach { recent ->
                    Row(Modifier.heightIn(min = Tokens.space12 + Tokens.space6), verticalAlignment = Alignment.CenterVertically) {
                        Row(Modifier.weight(1f).clickable { vault.open(recent.tree) }.padding(vertical = Tokens.space3),
                            verticalAlignment = Alignment.CenterVertically) {
                            Pixel("folder", Tokens.iconLg, rgba(colors().accent))
                            Column(Modifier.padding(start = Tokens.space3)) {
                                Text(recent.name, style = fonts.body(bold = true))
                                val provider = remember(context, recent.tree.authority) {
                                    val packages = context.packageManager
                                    recent.tree.authority?.let { packages.resolveContentProvider(it, 0) }
                                        ?.loadLabel(packages)?.toString()
                                }
                                if (!provider.isNullOrBlank()) {
                                    Text(provider, style = fonts.body(14), color = rgba(colors().textMuted))
                                }
                            }
                        }
                        IconButton({ vault.remove(recent) }, Modifier.named(TextKey.REMOVE)) { Pixel("close", Tokens.iconSm) }
                    }
                    HorizontalDivider(color = rgba(colors().hairline))
                }
                Spacer(Modifier.height(Tokens.space8))
            }
            Button(open, Modifier.fillMaxWidth().heightIn(min = Tokens.space12 + Tokens.space2), shape = RectangleShape) {
                Pixel("folder")
                Spacer(Modifier.width(Tokens.space2))
                Text(text(TextKey.OPEN_FOLDER), style = fonts.body(18, bold = true))
            }
            TextButton(vault::documentation, Modifier.fillMaxWidth(), shape = RectangleShape,
                colors = ButtonDefaults.textButtonColors(contentColor = rgba(colors().textLink))) {
                Pixel("book")
                Spacer(Modifier.width(Tokens.space2))
                Text(text(TextKey.OPEN_DOCUMENTATION), style = fonts.body(bold = true))
            }
        }
    }
}

fun Modifier.named(key: TextKey) = semantics { contentDescription = text(key) }
