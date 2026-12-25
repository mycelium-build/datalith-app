package build.mycelium.datalith

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
internal fun ThemeGallery(preferences: Preferences) {
    val context = LocalContext.current
    val systemDark = isSystemInDarkTheme()
    var dark by rememberSaveable { mutableStateOf(preferences.dark(systemDark)) }
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    var loading by remember { mutableStateOf(false) }
    var imported by remember { mutableStateOf<String?>(null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            loading = true
            val family = preferences.importFile(context.contentResolver, uri)
            loading = false
            if (family != null) {
                val theme = family.variants.firstOrNull { it.dark == dark } ?: family.variants.first()
                dark = theme.dark
                imported = theme.name
            }
        }
    }
    LaunchedEffect(preferences) { preferences.loadPersonal() }
    val builtIn = Preferences.builtIns.filter { it.dark == dark }
    val personal = preferences.personal.flatMap { family ->
        family.variants.filter { it.dark == dark }.map { it to family }
    }
    LaunchedEffect(dark, imported) {
        val target = personal.indexOfFirst { it.first.name == imported }
        if (target >= 0) grid.scrollToItem(builtIn.size + 2 + target)
        else grid.scrollToItem(0)
    }
    OutlinedButton({ picker.launch(arrayOf("application/json")) }, Modifier.fillMaxWidth(),
        enabled = !loading, shape = RectangleShape, colors = ButtonDefaults.outlinedButtonColors(contentColor = rgba(colors().text))) {
        Pixel("download", Tokens.iconSm)
        Spacer(Modifier.width(Tokens.space2))
        Text(text(if (loading) TextKey.LOADING else TextKey.IMPORT_THEME), style = LocalFonts.current.body())
    }
    Segments(TextKey.LIGHT, TextKey.DARK, dark) {
        imported = null
        dark = it
    }
    val minimum = with(LocalDensity.current) { LocalFonts.current.body(15).fontSize.toDp() * 10 }
    val current = preferences.variant(dark).name
    LazyVerticalGrid(GridCells.Adaptive(minimum), state = grid, horizontalArrangement = Arrangement.spacedBy(Tokens.space3),
        verticalArrangement = Arrangement.spacedBy(Tokens.space2), contentPadding = PaddingValues(bottom = Tokens.space8)) {
        item(span = { GridItemSpan(maxLineSpan) }) { Section(TextKey.BUILT_IN) }
        items(builtIn, key = { it.name }) { theme ->
            Preview(theme, current == theme.name, { preferences.select(theme) })
        }
        if (personal.isNotEmpty()) {
            item(span = { GridItemSpan(maxLineSpan) }) { Section(TextKey.PERSONAL_THEMES) }
            items(personal, key = { it.first.name }) { (theme, family) ->
                Preview(theme, current == theme.name, { preferences.select(theme) }, { preferences.remove(family) })
            }
        }
    }
}

@Composable
private fun Preview(theme: ThemeVariant, chosen: Boolean, choose: () -> Unit, remove: (() -> Unit)? = null) {
    var menu by remember { mutableStateOf(false) }
    val palette = theme.colors
    Box {
        Column(Modifier.fillMaxWidth().semantics { selected = chosen }.combinedClickable(
            onClick = choose, role = Role.RadioButton, onLongClickLabel = remove?.let { text(TextKey.DELETE_THEME) },
            onLongClick = if (remove != null) ({ menu = true }) else null)) {
            Row(Modifier.fillMaxWidth().background(rgba(palette.surfaceBar)).padding(Tokens.space2),
                horizontalArrangement = Arrangement.spacedBy(Tokens.space2), verticalAlignment = Alignment.CenterVertically) {
                Spacer(Modifier.size(Tokens.rowAndroid).background(rgba(palette.surfaceSunken)))
                Column(verticalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                    for ((ink, width) in listOf(palette.text to .7f, palette.textMuted to 1f, palette.textMuted to .8f, palette.accent to .4f)) {
                        Spacer(Modifier.fillMaxWidth(width).height(Tokens.space1).background(rgba(ink)))
                    }
                }
            }
            Row(Modifier.padding(vertical = Tokens.space1), verticalAlignment = Alignment.CenterVertically) {
                Text(theme.name, Modifier.weight(1f), style = LocalFonts.current.body(15, bold = chosen))
                if (chosen) Pixel("check", Tokens.iconSm, rgba(colors().textLink))
            }
        }
        if (remove != null) DropdownMenu(menu, { menu = false }) {
            DeleteItem { menu = false; remove() }
        }
    }
}

@Composable
internal fun PreferenceNotice(preferences: Preferences) {
    val removed = preferences.removed
    val warnings = preferences.warnings
    var dismissed by remember(warnings) { mutableStateOf(false) }
    val failure = preferences.error
    val message = failure ?: warnings.takeIf { it.isNotEmpty() && !dismissed && removed == null }?.joinToString("\n")
    if (removed == null && message == null) return
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.BottomCenter) {
        Column(Modifier.widthIn(max = Tokens.measure).padding(Tokens.space3).semantics { liveRegion = LiveRegionMode.Polite }) {
            if (message != null) Snackbar(dismissAction = {
                Tool(TextKey.CLOSE, "close") { if (failure != null) preferences.error = null else dismissed = true }
            }) {
                Text(message, Modifier.heightIn(max = Tokens.rowAndroid * 4).verticalScroll(rememberScrollState()))
            }
            if (removed != null) {
                val manager = LocalAccessibilityManager.current
                LaunchedEffect(removed) {
                    delay(manager?.calculateRecommendedTimeoutMillis(10_000, containsText = true, containsControls = true) ?: 10_000)
                    preferences.dismissUndo()
                }
                Snackbar(action = {
                    TextButton(preferences::undo, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inverseOnSurface)) {
                        Text(text(TextKey.UNDO))
                    }
                }) { Text(removed.first + text(TextKey.DELETED)) }
            }
        }
    }
}
