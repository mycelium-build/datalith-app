package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import build.mycelium.datalith.core.*

@Composable
internal fun Outline(
    vault: Vault, sections: List<NoteHeading>, active: Int, jump: (NoteHeading) -> Unit,
    document: @Composable (Boolean) -> Unit,
) {
    if (vault.current?.icon != "note") {
        document(false)
        return
    }
    val enabled = sections.size >= 2
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = Tokens.measure / 3
        val permanent = maxWidth >= Tokens.measure + width
        LaunchedEffect(enabled, permanent) {
            if (!enabled || permanent) vault.showOutline = false
        }
        val panel = @Composable {
            val state = rememberLazyListState()
            LaunchedEffect(active) {
                if (active >= 0 && state.layoutInfo.visibleItemsInfo.none { it.index == active }) state.scrollToItem(active)
            }
            Column(Modifier.fillMaxSize().padding(horizontal = Tokens.space3)) {
                val fonts = LocalFonts.current
                Text(text(TextKey.OUTLINE), Modifier.padding(Tokens.space4), style = fonts.body(19, bold = true))
                HorizontalDivider(color = rgba(colors().hairline))
                LazyColumn(state = state) {
                    itemsIndexed(sections) { i, heading ->
                        val current = i == active
                        Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
                            .passage(current).semantics { selected = current }.clickable {
                                vault.showOutline = false
                                jump(heading)
                            }.padding(start = Tokens.space3 * heading.level.toInt(), end = Tokens.space2, top = Tokens.space2, bottom = Tokens.space2),
                            verticalAlignment = Alignment.CenterVertically) {
                            Text(heading.text, style = fonts.body(17, bold = current).copy(
                                fontFamily = fonts.title(2, fonts.serifHeadings).fontFamily))
                        }
                    }
                }
            }
        }
        if (permanent) {
            Row(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f), contentAlignment = Alignment.TopCenter) {
                    Box(Modifier.widthIn(max = Tokens.measure)) { document(true) }
                }
                if (enabled) {
                    VerticalDivider()
                    Box(Modifier.width(width).safeDrawingPadding()) { panel() }
                }
            }
        } else FileDrawer(vault, files = panel, page = {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
                Box(Modifier.widthIn(max = Tokens.measure)) { document(false) }
            }
        }, right = true, enabled = enabled)
    }
}

@Composable
internal fun HeadingMenu(vault: Vault, share: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Tool(TextKey.OUTLINE, "menu") { open = true }
        DropdownMenu(open, { open = false }) {
            DropdownMenuItem({ Text(text(TextKey.OUTLINE)) }, { open = false; vault.showOutline = true })
            DropdownMenuItem({ Text(text(TextKey.SHARE)) }, { open = false; share() })
        }
    }
}

