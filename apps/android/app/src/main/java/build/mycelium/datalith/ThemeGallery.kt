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
    val scroll = rememberLazyListState()
    val notices = remember { mutableStateListOf<Notice>() }
    var reveal by remember { mutableStateOf<String?>(null) }
    fun remove(family: PersonalTheme) {
        runCatching {
            val deleted = deleteTheme(family.family, family.revision)
            val notice = Notice("Theme removed", false) { done ->
                runCatching {
                    deleted.undo()
                    personal = personalThemes()
                    prefs.reload()
                    done()
                }.onFailure { prefs.error = "This theme couldn’t be restored." }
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
        }.onFailure { prefs.error = "This theme couldn’t be removed." }
    }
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
                prefs.error = "The theme couldn’t be imported."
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
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val columns = gridColumns(maxWidth)
        LazyColumn(Modifier.fillMaxSize(), state = scroll) {
            item {
                FilledTonalButton({ select.launch(arrayOf("application/json", "text/plain", "application/octet-stream")) },
                    Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid),
                    colors = ButtonDefaults.filledTonalButtonColors(containerColor = colors.surfaceControl, contentColor = colors.text)) {
                    PixelIcon("download")
                    Spacer(Modifier.width(Tokens.fib8))
                    Text("Import…")
                }
                Segments(listOf("Light", "Dark"), if (dark) 1 else 0) { dark = it == 1 }
            }
            if (imported.isNotEmpty()) item { SectionTitle("Imported") }
            items(imported) { (variant, family) ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { ThemeTile(variant, selected) { prefs.select(variant) } }
                    IconButton({ remove(family) }) { PixelIcon("trash", "Remove theme", colors.danger) }
                }
            }
            item { SectionTitle("Built In") }
            items(builtIn.filter { it.dark == dark }.chunked(columns)) { group ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
                    group.forEach { variant ->
                        Box(Modifier.weight(1f)) { ThemeTile(variant, selected) { prefs.select(variant) } }
                    }
                    repeat(columns - group.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
        Messages(LocalFiles.current, notices)
    }
}

@Composable
private fun ThemeTile(theme: ThemeVariant, selected: String, choose: () -> Unit) {
    val swatch = theme.colors
    Column(Modifier.fillMaxWidth().cardPress().clickable(onClick = choose).padding(bottom = Tokens.fib13)) {
        Canvas(Modifier.fillMaxWidth().height(62.dp).border(Tokens.borderWidth, colors.border)) {
            drawRect(rgba(swatch.surface))
            val w = size.width
            val h = size.height
            drawRect(rgba(swatch.surfaceSunken), Offset(.05f * w, .1f * h), Size(.28f * w, .8f * h))
            listOf(swatch.text, swatch.textMuted, swatch.textMuted, swatch.accent).forEachIndexed { index, ink ->
                val length = listOf(.38f, .55f, .49f, .22f)[index]
                drawRect(rgba(ink), Offset(w * .39f, h * (.15f + index * .21f)), Size(w * length, h * .07f))
            }
        }
        Row(Modifier.padding(top = Tokens.fib5), verticalAlignment = Alignment.CenterVertically) {
            Text(theme.name, Modifier.weight(1f), style = styles.uiSecondary)
            if (selected == theme.name) SelectionMark("Selected", colors.surface)
        }
    }
}
