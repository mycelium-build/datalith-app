package build.mycelium.datalith

import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.BitmapFactory
import android.os.Bundle
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.core.net.toUri
import build.mycelium.datalith.core.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun Settings(preferences: Preferences, initial: TextKey = TextKey.SETTINGS, close: () -> Unit) {
    var page by rememberSaveable { mutableStateOf(initial) }
    var license by rememberSaveable { mutableStateOf<LicenseDocument?>(null) }
    val fonts = LocalFonts.current
    fun back() {
        if (page == initial) return close()
        when (page) {
            TextKey.SETTINGS -> close()
            TextKey.FONTS, TextKey.THEMES, TextKey.ABOUT -> page = TextKey.SETTINGS
            TextKey.LICENSES -> if (license == null) page = TextKey.ABOUT else license = null
            else -> page = TextKey.FONTS
        }
    }
    PredictiveBackHandler { progress ->
        progress.collect {}
        back()
    }
    key(page, license) {
        Surface(Modifier.fillMaxSize()) {
            Box(Modifier.safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
                Column(Modifier.widthIn(max = Tokens.measure).fillMaxSize().padding(horizontal = Tokens.space4)) {
                    IconButton(::back, Modifier.named(TextKey.BACK)) { Pixel("arrow-left") }
                    val title = license?.let(::licenseTitle) ?: text(page)
                    Title(title, Modifier.padding(vertical = Tokens.space3).semantics { heading() }, level = 1)
                    val document = license
                    when {
                        document != null -> LicenseText(document)
                        page == TextKey.THEMES -> ThemeGallery(preferences)
                        else -> Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Tokens.space6)) {
                            when (page) {
                                TextKey.SETTINGS -> {
                                    Section(TextKey.GENERAL)
                                    Text(text(TextKey.OPEN_DOCUMENTS_IN), style = fonts.body(bold = true))
                                    Modes(listOf(TextKey.READING, TextKey.EDITING), preferences.opening.mode.ordinal) {
                                        preferences.opening(OpeningMode.entries[it])
                                    }
                                    Section(TextKey.APPEARANCE)
                                    Modes(listOf(TextKey.SYSTEM, TextKey.LIGHT, TextKey.DARK), preferences.appearance.mode.ordinal) {
                                        preferences.appearance(ThemePreference.entries[it])
                                    }
                                    SettingsRow(text(TextKey.THEMES), "palette",
                                        listOf(false, true).joinToString(" · ") { preferences.variant(it).name }) { page = TextKey.THEMES }
                                    SettingsRow(text(TextKey.FONTS), "variables") { page = TextKey.FONTS }
                                    Section(TextKey.APP)
                                    SettingsRow(text(TextKey.ABOUT), "note") { page = TextKey.ABOUT }
                                }
                                TextKey.ABOUT -> About(preferences) { page = TextKey.LICENSES }
                                TextKey.LICENSES -> LicenseDocument.entries.forEach {
                                    SettingsRow(licenseTitle(it), "note") { license = it }
                                }
                                TextKey.FONTS -> FontRoles(fonts) { page = it }
                                else -> {
                                    val choices = if (page == TextKey.SERIF) fonts.serifs else Face.entries.filterNot { it == Face.PIXEL }
                                    choices.forEach { face ->
                                        val chosen = face == fonts.face(page)
                                        Row(Modifier.option { fonts.set(page, face) }.semantics { selected = chosen },
                                            verticalAlignment = Alignment.CenterVertically) {
                                            Text(face.label, Modifier.weight(1f), style = fonts.body().copy(fontFamily = fonts.families[face]))
                                            if (chosen) Pixel("check", Tokens.iconSm, rgba(colors().textLink))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun Section(key: TextKey) {
    Text(text(key), Modifier.padding(top = Tokens.space4, bottom = Tokens.space2).semantics { heading() },
        style = LocalFonts.current.body(21, bold = true))
}

@Composable
private fun Modes(labels: List<TextKey>, current: Int, choose: (Int) -> Unit) {
    FlowRow(Modifier.fillMaxWidth().selectableGroup()) {
        labels.forEachIndexed { index, label ->
            val selected = current == index
            Row(Modifier.heightIn(min = Tokens.rowAndroid).selectable(selected, role = Role.RadioButton) { choose(index) }
                .padding(end = Tokens.space4), verticalAlignment = Alignment.CenterVertically) {
                RadioButton(selected, null)
                Spacer(Modifier.width(Tokens.space2))
                Text(text(label), style = LocalFonts.current.body())
            }
        }
    }
}

@Composable
private fun SettingsRow(label: String, icon: String? = null, detail: String? = null, external: Boolean = false, go: () -> Unit) {
    Row(Modifier.option(go), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.space3)) {
        if (icon != null) Pixel(icon)
        Column(Modifier.weight(1f)) {
            Text(label, style = LocalFonts.current.body())
            if (detail != null) Text(detail, style = LocalFonts.current.body(15), color = rgba(colors().textMuted))
        }
        Pixel(if (external) "arrow-up-right" else "chevron-right", Tokens.iconSm)
    }
}

@Composable
private fun About(preferences: Preferences, licenses: () -> Unit) {
    val context = LocalContext.current
    val info = remember(context) {
        mobileAbout(context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: workspaceVersion())
    }
    val logo = remember { context.assets.open("logo/stable/datalith.png").use { BitmapFactory.decodeStream(it).asImageBitmap() } }
    Column(Modifier.fillMaxWidth().padding(vertical = Tokens.space4), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Tokens.space2)) {
        Image(logo, null, Modifier.size(Tokens.space12 + Tokens.space4))
        Title(text(TextKey.APP_NAME))
        Text(info.appVersion, color = rgba(colors().textMuted))
        Text(info.description, textAlign = TextAlign.Center)
        Text(info.copyright + " · " + licenseTitle(LicenseDocument.MIT), color = rgba(colors().textMuted), textAlign = TextAlign.Center)
    }
    for ((label, url) in listOf(TextKey.DOCUMENTATION to info.docsUrl, TextKey.PRIVACY_POLICY to info.privacyUrl,
        TextKey.TERMS_OF_SERVICE to info.termsUrl, TextKey.VIEW_RELEASE_SOURCE to info.sourceUrl)) {
        if (label == TextKey.VIEW_RELEASE_SOURCE) SettingsRow(text(TextKey.VIEW_LICENSES), go = licenses)
        SettingsRow(text(label), external = true) {
            // A null Custom Tabs session requests a tab in supporting browsers.
            val extras = Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) }
            try {
                context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()).putExtras(extras))
            } catch (_: ActivityNotFoundException) {
                preferences.error = text(TextKey.UNAVAILABLE)
            }
        }
    }
}

@Composable
private fun LicenseText(document: LicenseDocument) {
    val paragraphs by produceState<List<String>?>(null, document) {
        value = withContext(Dispatchers.Default) { licenseText(document).split("\n\n") }
    }
    val content = paragraphs
    if (content == null) CircularProgressIndicator()
    else SelectionContainer {
        LazyColumn(verticalArrangement = Arrangement.spacedBy(Tokens.space3)) {
            items(content) { Text(it, style = LocalFonts.current.body(15)) }
        }
    }
}

private fun Modifier.option(select: () -> Unit) =
    fillMaxWidth().heightIn(min = Tokens.rowAndroid).clickable(onClick = select).padding(vertical = Tokens.space3)

@Composable
private fun FontRoles(fonts: Fonts, choose: (TextKey) -> Unit) {
    FontChoice(TextKey.TITLE, fonts.serifTitle, fonts::titles)
    FontChoice(TextKey.HEADINGS, fonts.serifHeadings, fonts::headings)
    Title(text(TextKey.TITLE), serif = fonts.serifTitle)
    Text(text(TextKey.PREVIEW_HEADING), style = fonts.title(1, fonts.serifHeadings))
    Text(text(TextKey.PREVIEW_BODY), style = fonts.body(role = TextKey.READING))
    Spacer(Modifier.height(Tokens.space4))

    listOf(TextKey.SERIF, TextKey.INTERFACE, TextKey.READING, TextKey.CODE).forEach { role ->
        if (role != TextKey.SERIF || fonts.serifTitle || fonts.serifHeadings) {
            Row(Modifier.option { choose(role) }, verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(text(role), style = fonts.body(15), color = rgba(colors().textMuted))
                    Text(fonts.face(role).label, style = fonts.body(role = role))
                }
                Pixel("chevron-right", Tokens.iconSm)
            }
        }
    }
}

@Composable
private fun FontChoice(key: TextKey, selected: Boolean, select: (Boolean) -> Unit) {
    val fonts = LocalFonts.current
    Text(text(key), style = fonts.body(bold = true))
    Spacer(Modifier.height(Tokens.space2))
    Segments(TextKey.PIXEL, TextKey.SERIF, selected, select)
    Spacer(Modifier.height(Tokens.space4))
}

@Composable
internal fun Segments(first: TextKey, second: TextKey, selected: Boolean, select: (Boolean) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        listOf(first, second).forEachIndexed { index, label ->
            val checked = selected == (index == 1)
            SegmentedButton(selected = checked, onClick = { select(index == 1) },
                shape = if (LocalSquare.current) RectangleShape else SegmentedButtonDefaults.itemShape(index, 2),
                icon = {}) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                    if (checked) Pixel("check", Tokens.iconSm, rgba(colors().textLink))
                    Text(text(label), style = LocalFonts.current.body())
                }
            }
        }
    }
}
