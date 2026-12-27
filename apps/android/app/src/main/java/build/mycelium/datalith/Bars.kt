package build.mycelium.datalith

import androidx.compose.animation.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.Entry

class Bars : NestedScrollConnection {
    var visible by mutableStateOf(true)
        private set

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (consumed.y != 0f) visible = consumed.y > 0
        return Offset.Zero
    }
}

@Composable
fun BoxScope.NavigationBars(
    folder: Folder, bars: Bars, navigate: (Entry, Visit) -> Unit, openTabs: () -> Unit,
) {
    val tabs = folder.tabs
    val tab = tabs.current
    val scroll = tab.scroll
    val scrolled by remember(scroll) { derivedStateOf { scroll.firstVisibleItemIndex > 0 } }
    val page = tab.page
    androidx.compose.animation.AnimatedVisibility(
        visible = bars.visible && scrolled && page != null, modifier = Modifier.align(Alignment.TopCenter),
        enter = slideInVertically(), exit = slideOutVertically(),
    ) {
        if (page != null) Box(Modifier.fillMaxWidth().background(colors.surfaceSidebar)
            .statusBarsPadding().heightIn(min = Tokens.barAndroid).padding(horizontal = Tokens.marginAndroid),
            contentAlignment = Alignment.CenterStart) {
            Box(Modifier.padding(end = Tokens.barAndroid)) { FileTitle(page.entry, navigate, compact = true) }
        }
    }
    if (page?.note != null && folder.writable) {
        androidx.compose.animation.AnimatedVisibility(
            visible = bars.visible, modifier = Modifier.align(Alignment.TopEnd),
            enter = slideInVertically(), exit = slideOutVertically(),
        ) {
            IconButton(onClick = { folder.editing.begin(page, 0) },
                Modifier.statusBarsPadding().padding(top = Tokens.fib5, end = Tokens.fib8)) {
                PixelIcon("pen", "Edit note")
            }
        }
    }
    androidx.compose.animation.AnimatedVisibility(
        visible = bars.visible, modifier = Modifier.align(Alignment.BottomCenter),
        enter = slideInVertically { it }, exit = slideOutVertically { it },
    ) {
        Row(
            Modifier.navigationBarsPadding().fillMaxWidth().padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Island {
                Arrow("chevron-left", "Back", tab.back) { navigate(it, Visit.Back) }
                Arrow("chevron-right", "Forward", tab.forward) { navigate(it, Visit.Forward) }
            }
            Spacer(Modifier.weight(1f))
            Island {
                IconButton(onClick = openTabs, Modifier.semantics { contentDescription = "Open notes" }) {
                    Box(Modifier.size(Tokens.iconMd).border(Tokens.focusWidth, colors.text), Alignment.Center) {
                        Text(tabs.all.size.toString(), style = Styles.caption)
                    }
                }
            }
            Spacer(Modifier.width(Tokens.barAndroid + Tokens.fib8))
        }
    }
}

@Composable
private fun Island(content: @Composable RowScope.() -> Unit) {
    Surface(shape = CircleShape, color = colors.surfaceControl, contentColor = colors.text, shadowElevation = 4.dp) {
        Row(Modifier.heightIn(min = Tokens.barAndroid).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically, content = content)
    }
}

@Composable
private fun Arrow(icon: String, label: String, entry: Entry?, pick: (Entry) -> Unit) {
    IconButton(onClick = { entry?.let(pick) }, enabled = entry != null) {
        PixelIcon(icon, label, if (entry == null) colors.textFaint else colors.text, small = true)
    }
}

@Composable
fun FileTitle(entry: Entry, navigate: (Entry, Visit) -> Unit, compact: Boolean = false) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.heightIn(min = Tokens.rowAndroid).clickable { menu = true },
            verticalAlignment = Alignment.CenterVertically) {
            Text(entry.title, Modifier.weight(1f, fill = false).semantics { heading() },
                style = if (compact) Styles.h1 else Styles.noteTitle)
            Spacer(Modifier.width(Tokens.fib8))
            PixelIcon("chevron-down", "File menu", colors.textMuted, small = true)
        }
        FileMenu(menu, { menu = false }) { navigate(entry, Visit.NewTab) }
    }
}

@Composable
fun FileMenu(open: Boolean, dismiss: () -> Unit, newTab: () -> Unit) {
    DropdownMenu(expanded = open, onDismissRequest = dismiss, containerColor = colors.surfaceControl) {
        DropdownMenuItem(
            text = { Text("Open in a new tab") }, leadingIcon = { PixelIcon("plus") },
            onClick = { dismiss(); newTab() },
        )
    }
}
