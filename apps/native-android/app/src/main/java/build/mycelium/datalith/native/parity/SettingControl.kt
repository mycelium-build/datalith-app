package build.mycelium.datalith.native.parity

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.LicenceRow
import build.mycelium.datalith.core.SettingControl
import build.mycelium.datalith.core.SettingRow
import build.mycelium.datalith.core.ThemeFamilyView
import build.mycelium.datalith.core.ThemeVariantView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.shell.AdaptiveSheet
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.color
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.family
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel

// The registry of SettingControl (architecture §12.4, §12.7): one way to draw and answer each
// kind of settings row, the same kinds as iOS's. A new kind fails this build until it is drawn here.
// A row's key is its test tag; the gallery's cards and the licences are content, tagged
// `theme.variant.*` and `licence.*`.

/** One row of a settings page. */
@Composable
fun SettingRowView(row: SettingRow, dispatch: (Action) -> Unit) {
    when (val control = row.control) {
        is SettingControl.Choice -> {
            var picking by rememberSaveable { mutableStateOf(false) }
            RowLine(row, chevron = true) { picking = true }
            if (picking)
                Picker(row.label, { picking = false }) {
                    for (option in control.options)
                        Choice(option.label, option.selected, fonts.chrome) {
                            dispatch(Action.SettingSet(row.id, option.key))
                            picking = false
                        }
                }
        }
        is SettingControl.Navigate ->
            RowLine(row, chevron = true) { dispatch(Action.SettingsPagePushed(control.page)) }
        is SettingControl.Link -> {
            val uri = LocalUriHandler.current
            RowLine(row, icon = IconId.ARROW_UP_RIGHT) { uri.openUri(control.url) }
        }
        is SettingControl.Info -> {
            val clipboard = LocalContext.current.getSystemService(ClipboardManager::class.java)
            val copy = {
                clipboard.setPrimaryClip(ClipData.newPlainText(row.label, row.valueText.orEmpty()))
            }
            RowLine(row, hold = if (control.copyable) copy else null)
        }
        is SettingControl.Run ->
            RowLine(row, icon = control.icon, labelColor = colors.accent) {
                dispatch(Action.Command(control.command))
            }
        is SettingControl.ThemeGallery -> Gallery(control.families, dispatch)
        is SettingControl.FontFamily -> {
            var picking by rememberSaveable { mutableStateOf(false) }
            val chosen = control.options.firstOrNull { it.selected }
            RowLine(row, chevron = true, valueFont = chosen?.face?.family) { picking = true }
            if (picking)
                Picker(row.label, { picking = false }) {
                    for (option in control.options)
                        Choice(option.label, option.selected, option.face.family) {
                            dispatch(Action.SettingSet(row.id, option.key))
                            picking = false
                        }
                }
        }
        is SettingControl.LicenceList -> Licences(control.licences)
    }
}

/** A row: its label, its value, a glyph; tapped or held. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RowLine(
    row: SettingRow,
    chevron: Boolean = false,
    icon: IconId? = null,
    valueFont: FontFamily? = null,
    labelColor: androidx.compose.ui.graphics.Color = colors.fg,
    hold: (() -> Unit)? = null,
    click: (() -> Unit)? = null,
) {
    Row(
        Modifier.fillMaxWidth()
            .testTag(row.key)
            .semantics(mergeDescendants = true) {
                contentDescription = row.label
                row.valueText?.let { stateDescription = it }
            }
            .combinedClickable(
                enabled = row.enabled && (click != null || hold != null),
                onLongClick = hold,
                onClick = { click?.invoke() },
            )
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (icon != null) Glyph(icon.drawable, tint = labelColor)
        FlowRow(
            Modifier.weight(1f),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(row.label, color = labelColor, fontFamily = fonts.chrome, fontSize = 16.sp)
            row.valueText?.let {
                Text(it, color = colors.muted, fontFamily = valueFont ?: fonts.chrome, fontSize = 16.sp)
            }
        }
        if (chevron) Glyph(IconId.CHEVRON_RIGHT.drawable)
    }
}

/** The sheet of a choice: its options, the selected one checked. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun Picker(title: String, dismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    AdaptiveSheet(onDismissRequest = dismiss) {
        Column(
            Modifier.fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
        ) {
            Text(
                title,
                Modifier.padding(vertical = 8.dp).semantics { heading() },
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 18.sp,
            )
            content()
        }
    }
}

@Composable
private fun Choice(text: String, selected: Boolean, font: FontFamily, click: () -> Unit) {
    Row(
        Modifier.fillMaxWidth()
            .selectable(selected, role = Role.RadioButton, onClick = click)
            .heightIn(min = 52.dp)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, Modifier.weight(1f), fontFamily = font, color = colors.fg)
        if (selected) Glyph(IconId.CHECK.drawable, tint = colors.accent)
    }
}

/** The theme cards, two to a line on a phone. */
@Composable
private fun Gallery(families: List<ThemeFamilyView>, dispatch: (Action) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(8.dp)) {
        val columns = if (maxWidth < 600.dp) 2 else (maxWidth / 220.dp).toInt().coerceIn(3, 4)
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (line in families.chunked(columns)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (family in line) Box(Modifier.weight(1f)) { ThemeCard(family, dispatch) }
                    repeat(columns - line.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

/** A family's card: the variant shown, its chips to preview the others, Remove when imported. */
@Composable
private fun ThemeCard(family: ThemeFamilyView, dispatch: (Action) -> Unit) {
    var preview by rememberSaveable(family.name) { mutableStateOf<String?>(null) }
    val shown =
        family.variants.firstOrNull { it.name == preview }
            ?: family.variants.firstOrNull { it.name == family.shown }
            ?: family.variants.first()
    val shape = RoundedCornerShape(10.dp)
    Column(
        Modifier.fillMaxWidth()
            .clip(shape)
            .background(colors.bg)
            .border(if (shown.applied) 2.dp else 1.dp, if (shown.applied) colors.accent else colors.border, shape)
            .padding(7.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Column(
            Modifier.fillMaxWidth()
                .testTag("theme.variant.${shown.name}")
                .semantics(mergeDescendants = true) {
                    contentDescription = shown.applyLabel
                    selected = shown.applied
                }
                .clickable { dispatch(Action.ThemeVariantApplied(shown.name)) },
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Miniature(shown)
            Text(family.name, color = colors.fg, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (variant in family.variants) {
                val active = variant.name == shown.name
                Text(
                    variant.label,
                    Modifier.clip(CircleShape)
                        .background(if (active) color(variant.colors.selection) else colors.mutedSurface)
                        .semantics {
                            contentDescription = variant.previewLabel
                            selected = active
                        }
                        .clickable { preview = variant.name }
                        .heightIn(min = 32.dp)
                        .padding(horizontal = 8.dp, vertical = 6.dp),
                    color = colors.fg,
                    fontSize = 12.sp,
                )
            }
            if (family.removable)
                Box(
                    Modifier.size(32.dp)
                        .semantics(mergeDescendants = true) {
                            contentDescription = family.removeLabel
                            role = Role.Button
                        }
                        .clickable { dispatch(Action.ThemeRemoved(family.name)) },
                    contentAlignment = Alignment.Center,
                ) {
                    Glyph(IconId.TRASH.drawable, tint = colors.danger)
                }
        }
    }
}

/** A variant drawn small: its title bar, sidebar, text and accents. */
@Composable
private fun Miniature(variant: ThemeVariantView) {
    val c = variant.colors
    val shape = RoundedCornerShape(5.dp)
    Column(
        Modifier.fillMaxWidth()
            .height(72.dp)
            .clip(shape)
            .background(color(c.background))
            .border(1.dp, color(c.border), shape)
    ) {
        Box(Modifier.fillMaxWidth().height(7.dp).background(color(c.titleBar)))
        Row(Modifier.fillMaxSize()) {
            Column(
                Modifier.width(24.dp).fillMaxHeight().background(color(c.sidebar)).padding(3.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Box(Modifier.fillMaxWidth().height(5.dp).background(color(c.sidebarAccent)))
                Box(Modifier.width(13.dp).height(3.dp).background(color(c.sidebarBorder)))
                Box(Modifier.width(9.dp).height(3.dp).background(color(c.sidebarBorder)))
            }
            Column(Modifier.padding(5.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(Modifier.width(48.dp).height(6.dp).background(color(c.foreground)))
                Box(Modifier.width(64.dp).height(4.dp).background(color(c.mutedForeground)))
                Box(Modifier.width(36.dp).height(5.dp).background(color(c.muted)))
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.width(18.dp).height(6.dp).background(color(c.primary)))
                    Box(Modifier.width(18.dp).height(3.dp).background(color(c.link)))
                    Box(Modifier.size(5.dp).clip(CircleShape).background(color(c.accent)))
                }
            }
        }
    }
}

/** The licences, Datalith's first; one opens its full text. */
@Composable
private fun Licences(licences: List<LicenceRow>) {
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    Column {
        licences.forEachIndexed { index, licence ->
            Row(
                Modifier.fillMaxWidth()
                    .testTag("licence.$index")
                    .semantics(mergeDescendants = true) { contentDescription = licence.title }
                    .clickable { open = licence.key }
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(licence.title, Modifier.weight(1f), color = colors.fg)
                Glyph(IconId.CHEVRON_RIGHT.drawable)
            }
        }
    }
    val key = open ?: return
    val app = LocalContext.current.applicationContext as DatalithApp
    val text = remember(key) { app.core.licenceText(key) }
    val title = licences.firstOrNull { it.key == key }?.title.orEmpty()
    Dialog({ open = null }, DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(colors.bg).systemBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.size(48.dp)
                        .semantics(mergeDescendants = true) { 
                            contentDescription = backLabel
                            role = Role.Button
                        }
                        .clickable { open = null },
                    contentAlignment = Alignment.Center,
                ) {
                    Glyph(IconId.CHEVRON_LEFT.drawable, tint = colors.fg, followsText = false)
                }
                Text(title, Modifier.semantics { heading() }, fontFamily = pixel, color = colors.fg, fontSize = 18.sp)
            }
            Text(
                text,
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp),
                color = colors.fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 12.sp,
            )
        }
    }
}
