@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.compose.ui.geometry.*
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first

@Composable
fun ThemeGallery(prefs: Preferences) {
    var dark by remember { mutableStateOf(prefs.appearance.mode == ThemePreference.DARK) }
    val resolver = LocalContext.current.contentResolver
    val scope = rememberCoroutineScope()
    val builtIn = remember { builtInThemes() }
    var personal by remember { mutableStateOf(runCatching { personalThemes() }.getOrDefault(emptyList())) }
    var removing by remember { mutableStateOf<PersonalTheme?>(null) }
    val scroll = rememberLazyListState()
    val notices = remember { mutableStateListOf<Notice>() }
    var reveal by remember { mutableStateOf<String?>(null) }
    val select = rememberLauncherForActivityResult(OpenDocument()) { uri ->
        if (uri != null) scope.launch {
            try {
                val theme = withContext(Dispatchers.IO) {
                    val bytes = requireNotNull(resolver.openInputStream(uri)).use {
                        it.bounded(themeImportLimit().toInt())
                    }
                    importTheme(bytes)
                }
                personal = personalThemes()
                val choice = theme.variants.firstOrNull { it.dark == dark } ?: theme.variants.first()
                dark = choice.dark
                prefs.select(choice)
                reveal = choice.name
                notices.add(Notice("Imported “" + choice.name + "”", false))
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                prefs.error = "The theme could not be imported."
            }
        }
    }
    val selected = prefs.variant(dark).variant.name
    val imported = personal.flatMap { family -> family.variants.filter { it.dark == dark }.map { it to family } }
    LaunchedEffect(reveal, imported) {
        val name = reveal ?: return@LaunchedEffect
        val index = imported.indexOfFirst { it.first.name == name }
        if (index >= 0) {
            scroll.animateScrollToItem(index + 2)
            reveal = null
        }
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), state = scroll) {
            item {
                FilledTonalButton({ select.launch(arrayOf("application/json", "text/plain", "application/octet-stream")) },
                    Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid),
                    colors = ButtonDefaults.filledTonalButtonColors(containerColor = colors.surfaceControl, contentColor = colors.text)) {
                    PixelIcon("download")
                    Text("  Import…")
                }
                Segments(listOf("Light", "Dark"), if (dark) 1 else 0) { dark = it == 1 }
            }
            if (imported.isNotEmpty()) item { SectionTitle("Imported") }
            items(imported) { (variant, family) ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { ThemeTile(variant, selected) { prefs.select(variant) } }
                    IconButton({ removing = family }) { PixelIcon("trash", "Remove theme", colors.danger) }
                }
            }
            item { SectionTitle("Built in") }
            items(builtIn.filter { it.dark == dark }.chunked(2)) { pair ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    pair.forEach { variant ->
                        Box(Modifier.weight(1f)) { ThemeTile(variant, selected) { prefs.select(variant) } }
                    }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
        Messages(LocalFiles.current, notices)
    }
    removing?.let { family ->
        AlertDialog({ removing = null }, title = { Text("Remove " + family.family + "?") },
            confirmButton = { TextButton({
                runCatching {
                    val deleted = deleteTheme(family.family, family.revision)
                    val notice = Notice("Theme removed", false) { done ->
                        runCatching {
                            deleted.undo()
                            personal = personalThemes()
                            prefs.reload()
                            done()
                        }.onFailure { prefs.error = "This theme could not be restored." }
                    }
                    notices.add(notice)
                    scope.launch {
                        try {
                            snapshotFlow { notice !in notices }.first { it }
                        } finally {
                            deleted.close()
                        }
                    }
                    personal = personalThemes()
                    prefs.reload()
                }.onFailure { prefs.error = "This theme could not be removed." }
                removing = null
            }) { Text("Remove", color = colors.danger) } },
            dismissButton = { TextButton({ removing = null }) { Text("Cancel") } })
    }
}

@Composable
private fun ThemeTile(theme: ThemeVariant, selected: String, choose: () -> Unit) {
    val swatch = theme.colors
    Column(Modifier.fillMaxWidth().clickable(onClick = choose).padding(bottom = 12.dp)) {
        Canvas(Modifier.fillMaxWidth().height(62.dp).border(1.dp, colors.border)) {
            drawRect(rgba(swatch.surface))
            val w = size.width
            val h = size.height
            drawRect(rgba(swatch.surfaceSunken), Offset(.05f * w, .1f * h), Size(.28f * w, .8f * h))
            listOf(swatch.text, swatch.textMuted, swatch.textMuted, swatch.accent).forEachIndexed { index, ink ->
                val length = listOf(.38f, .55f, .49f, .22f)[index]
                drawRect(rgba(ink), Offset(w * .39f, h * (.15f + index * .21f)), Size(w * length, h * .07f))
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(theme.name, Modifier.weight(1f), style = styles.uiSecondary)
            if (selected == theme.name) PixelIcon("check", "Selected", colors.accent, small = true)
        }
    }
}
