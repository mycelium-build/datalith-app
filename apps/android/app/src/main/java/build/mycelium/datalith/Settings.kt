package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import build.mycelium.datalith.core.TextKey
import build.mycelium.datalith.core.text

@Composable
fun Settings(close: () -> Unit) {
    var page by remember { mutableStateOf(TextKey.SETTINGS) }
    val fonts = LocalFonts.current
    fun back() {
        when (page) {
            TextKey.SETTINGS -> close()
            TextKey.FONTS -> page = TextKey.SETTINGS
            else -> page = TextKey.FONTS
        }
    }
    key(page) {
        BackHandler { back() }
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.space4)) {
                IconButton(::back, Modifier.named(TextKey.BACK)) { Pixel("arrow-left") }
                Title(text(page), Modifier.padding(vertical = Tokens.space4), level = 1)
                when (page) {
                    TextKey.SETTINGS -> Row(Modifier.option { page = TextKey.FONTS }, verticalAlignment = Alignment.CenterVertically) {
                        Pixel("variables")
                        Text(text(TextKey.FONTS), Modifier.weight(1f).padding(horizontal = Tokens.space3), style = fonts.body())
                        Pixel("chevron-right", Tokens.iconSm)
                    }
                    TextKey.FONTS -> FontRoles(fonts) { page = it }
                    else -> {
                        val choices = if (page == TextKey.SERIF) fonts.serifs else Face.entries.filterNot { it == Face.PIXEL }
                        choices.forEach { face ->
                            Row(Modifier.option { fonts.set(page, face) }, verticalAlignment = Alignment.CenterVertically) {
                                Text(face.label, Modifier.weight(1f), style = fonts.body().copy(fontFamily = fonts.families[face]))
                                if (face == fonts.face(page)) Pixel("check", Tokens.iconSm, rgba(colors().textLink))
                            }
                        }
                    }
                }
            }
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
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        listOf(false, true).forEachIndexed { index, serif ->
            SegmentedButton(selected = selected == serif, onClick = { select(serif) },
                shape = SegmentedButtonDefaults.itemShape(index, 2),
                icon = {}) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                    if (selected == serif) Pixel("check", Tokens.iconSm, rgba(colors().textLink))
                    Text(text(if (serif) TextKey.SERIF else TextKey.PIXEL), style = fonts.body())
                }
            }
        }
    }
    Spacer(Modifier.height(Tokens.space4))
}
