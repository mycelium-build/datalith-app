@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.activity.compose.BackHandler
import androidx.compose.ui.platform.LocalUriHandler

private enum class SettingsPage(val title: String) {
    Main("Settings"), Themes("Themes"), Fonts("Fonts"), About("About")
}

@Composable
fun Settings(close: () -> Unit) {
    var page by remember { mutableStateOf(SettingsPage.Main) }
    var role by remember { mutableStateOf<FontRole?>(null) }
    val prefs = LocalPreferences.current
    fun back() {
        when {
            role != null -> role = null
            page != SettingsPage.Main -> page = SettingsPage.Main
            else -> close()
        }
    }
    ModalBottomSheet(close, sheetState = expandedSheet(), containerColor = colors.surface) {
        BackHandler { back() }
        Column(Modifier.fillMaxSize()) {
            val inset = Tokens.marginAndroid - (Tokens.rowAndroid - Tokens.iconMd * 5 / 7) / 2
            Row(Modifier.padding(start = inset, end = Tokens.marginAndroid).heightIn(min = Tokens.barAndroid),
                horizontalArrangement = Arrangement.spacedBy(Tokens.fib13), verticalAlignment = Alignment.CenterVertically) {
                IconButton(::back) {
                    if (page == SettingsPage.Main) PixelIcon("close", "Close settings")
                    else PixelIcon("chevron-left", "Back")
                }
                Text(role?.title ?: page.title, style = styles.uiSection)
            }
            prefs.error?.let { problem ->
                Text(problem, Modifier.padding(horizontal = Tokens.marginAndroid).clickable { prefs.error = null }.padding(vertical = Tokens.fib13), color = colors.danger.readableOn(colors.surface))
            }
            val positions = rememberSaveableStateHolder()
            AnimatedContent(page to role, modifier = Modifier.padding(horizontal = Tokens.marginAndroid).fillMaxSize(), transitionSpec = {
                val forward = targetState.second != null || initialState.first == SettingsPage.Main
                val ease = CubicBezierEasing(.2f, .8f, .2f, 1f)
                val slide = slideInHorizontally(tween(300, easing = ease)) {
                    (it * if (forward) .3f else -.3f).toInt()
                }
                (slide + fadeIn(tween(300, easing = ease))) togetherWith ExitTransition.None
            }) { (screen, selected) ->
                positions.SaveableStateProvider(screen.name + selected?.name.orEmpty()) {
                    when {
                        selected != null -> FontList(prefs, selected)
                        screen == SettingsPage.Main -> MainSettings(prefs) { page = it }
                        screen == SettingsPage.Fonts -> Fonts(prefs) { role = it }
                        screen == SettingsPage.Themes -> ThemeGallery(prefs)
                        else -> About()
                    }
                }
            }
        }
    }
}

@Composable
private fun MainSettings(prefs: Preferences, go: (SettingsPage) -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState())) {
        SectionTitle("General")
        Text("Open documents in", style = styles.uiStrong)
        Segments(listOf("Reading", "Writing"), prefs.opening.mode.ordinal) { prefs.mode(OpeningMode.entries[it]) }
        Row(Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
            PixelIcon("todo")
            Text("Done tasks at the bottom", Modifier.weight(1f))
            Switch(prefs.doneLast, { prefs.set("doneLast", it.toString()) })
        }
        Text("Search results", style = styles.uiStrong)
        val limits = prefs.limits.choices
        Segments(limits.map { it.toString() }, limits.indexOf(prefs.searchLimit)) {
            prefs.set("searchLimit", limits[it].toString())
        }
        SectionTitle("Appearance")
        Segments(listOf("System", "Light", "Dark"), prefs.appearance.mode.ordinal) {
            prefs.appearance(ThemePreference.entries[it])
        }
        SettingsRow("Themes", "palette", prefs.light.variant.name + " · " + prefs.dark.variant.name) {
            go(SettingsPage.Themes)
        }
        SettingsRow("Fonts", "type") { go(SettingsPage.Fonts) }
        SectionTitle("App")
        SettingsRow("About", "note") { go(SettingsPage.About) }
    }
}

@Composable
fun SectionTitle(title: String) {
    Text(title, Modifier.padding(top = Tokens.fib21, bottom = Tokens.fib13), style = styles.uiSection)
}

@Composable
fun Segments(labels: List<String>, index: Int, select: (Int) -> Unit) {
    val tick = selectionTick()
    Box(Modifier.fillMaxWidth().padding(vertical = Tokens.fib8).selectableGroup()) {
        ConnectedChoices("", labels, labels[index], { colors.text }) { value ->
            val next = labels.indexOf(value)
            if (next != index) tick()
            select(next)
        }
    }
}

@Composable
private fun SettingsRow(title: String, icon: String, extra: String? = null, click: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid).clickable(onClick = click),
        verticalAlignment = Alignment.CenterVertically) {
        PixelIcon(icon)
        Column(Modifier.weight(1f).padding(horizontal = Tokens.fib13)) {
            Text(title)
            if (extra != null) Text(extra, color = colors.textMuted, style = styles.uiSecondary)
        }
        PixelIcon("chevron-right", small = true)
    }
}

@Composable
private fun Fonts(prefs: Preferences, choose: (FontRole) -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState())) {
        Text("Note title", style = styles.uiStrong)
        Segments(listOf("Pixel", "Serif"), if (prefs.serifTitle) 1 else 0) { prefs.set("serifTitle", (it == 1).toString()) }
        Text("Headings in the note", style = styles.uiStrong)
        Segments(listOf("Pixel", "Serif"), if (prefs.serifHeadings) 1 else 0) {
            prefs.set("serifHeadings", (it == 1).toString())
        }
        HorizontalDivider()
        Text("My notes", Modifier.padding(vertical = Tokens.fib8), style = styles.noteTitle)
        Text("Headings", style = styles.h1)
        Text("This is the text of a note.", Modifier.padding(vertical = Tokens.fib8), style = styles.body)
        FontRole.entries.forEach { role ->
            val family = prefs.font(role)
            Row(Modifier.fillMaxWidth().clickable { choose(role) }.padding(vertical = Tokens.fib13),
                verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(role.title, style = styles.uiSecondary, color = colors.textMuted)
                    Text(family, fontFamily = FontCatalog.families.getValue(family))
                }
                PixelIcon("chevron-right", small = true)
            }
        }
    }
}

@Composable
private fun FontList(prefs: Preferences, role: FontRole) {
    LazyColumn {
        items(role.choices) { family ->
            if (role == FontRole.Reading && family == FontCatalog.serifs.first()) SectionTitle("Serif")
            Row(Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid).clickable {
                prefs.set("font" + role.name, family)
            }, verticalAlignment = Alignment.CenterVertically) {
                Text(family, Modifier.weight(1f), fontFamily = FontCatalog.families.getValue(family))
                if (prefs.font(role) == family) SelectionMark("Selected", colors.surface)
            }
        }
    }
}

@Composable
private fun About() {
    val details = remember { mobileAbout(workspaceVersion()) }
    val opener = LocalUriHandler.current
    var license by remember { mutableStateOf<LicenseDocument?>(null) }
    Column(Modifier.verticalScroll(rememberScrollState())) {
        Brand(Modifier.padding(top = Tokens.fib21, bottom = Tokens.fib13).offset(x = -Tokens.fib21))
        Text("Datalith " + details.appVersion, style = styles.uiSection)
        Text(details.description, Modifier.padding(vertical = Tokens.fib13))
        Text(details.copyright, Modifier.padding(bottom = Tokens.fib21), style = styles.caption)
        mapOf("Documentation" to details.docsUrl, "Privacy" to details.privacyUrl,
            "Terms of Use" to details.termsUrl, "Source" to details.sourceUrl).forEach { (label, url) ->
            SettingsRow(label, "arrow-up-right") { runCatching { opener.openUri(url) } }
        }
        LicenseDocument.entries.forEach { document ->
            SettingsRow(licenseTitle(document), "file") { license = document }
        }
    }
    license?.let { document ->
        ModalBottomSheet({ license = null }, sheetState = expandedSheet(), containerColor = colors.surface) {
            val paragraphs = remember(document) { licenseText(document).split("\n\n") }
            LazyColumn(contentPadding = PaddingValues(horizontal = Tokens.marginAndroid, vertical = Tokens.fib13),
                verticalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
                items(paragraphs) { block ->
                    Text(remember(block) { licenseParagraph(block) }, style = styles.uiSecondary)
                }
            }
        }
    }
}

private fun licenseParagraph(block: String): String {
    val structured = block.lineSequence().any {
        it.startsWith('|') || it.startsWith("- ") || it.startsWith('#') ||
            it.startsWith("    ") || it.count { c -> c == ':' } >= 2
    }
    return if (structured) block else block.replace('\n', ' ')
}
