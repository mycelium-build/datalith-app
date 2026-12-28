package build.mycelium.datalith

import androidx.compose.foundation.*
import build.mycelium.datalith.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.gestures.*
import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OpenNotes(tabs: NoteTabs, button: Offset, expand: (Rect) -> Unit, dismiss: () -> Unit) {
    val motion = MaterialTheme.motionScheme
    val reveal = remember { Animatable(0f) }
    LaunchedEffect(Unit) { reveal.animateTo(1f, motion.defaultSpatialSpec()) }
    ModalBottomSheet(
        modifier = Modifier.graphicsLayer {
            transformOrigin = TransformOrigin(button.x / size.width, 1f)
            scaleX = .65f + .35f * reveal.value
            scaleY = scaleX
        },
        onDismissRequest = dismiss, sheetState = rememberBottomSheetState(initialValue = SheetValue.Hidden,
            enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded)),
        containerColor = colors.surfaceBar, contentColor = colors.text, scrimColor = colors.scrim,
    ) {
        Box(Modifier.fillMaxSize()) {
            val scroll = rememberLazyGridState(tabs.all.indexOf(tabs.current))
            LazyVerticalGrid(GridCells.Fixed(2), state = scroll,
                horizontalArrangement = Arrangement.spacedBy(Tokens.fib13),
                contentPadding = PaddingValues(start = Tokens.fib13, end = Tokens.fib13, bottom = 90.dp),
                verticalArrangement = Arrangement.spacedBy(Tokens.fib13),
            ) {
                items(tabs.all, key = { it.id }) { tab ->
                    val close = { tabs.close(tab) }
                    var bounds by remember { mutableStateOf(Rect.Zero) }
                    Box(Modifier.animateItem(motion.fastEffectsSpec(), motion.fastSpatialSpec(), motion.fastEffectsSpec())
                        .onGloballyPositioned { bounds = it.boundsInWindow() }.swipeAway(close = close)) {
                        NoteCard(tab.page, tabs.current === tab, { tabs.select(tab); expand(bounds) }, close)
                    }
                }
            }
            FloatingActionButton(
                onClick = { tabs.add(); dismiss() },
                modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
                containerColor = colors.accent, contentColor = colors.textOnAccent,
            ) { PixelIcon("plus", "New tab") }
        }
    }
}

@Composable
private fun NoteCard(page: Page?, active: Boolean, select: () -> Unit, close: () -> Unit) {
    val title = page?.entry?.displayTitle ?: "Empty Tab"
    val line = if (active) BorderStroke(Tokens.focusWidth, colors.accent) else BorderStroke(Tokens.borderWidth, colors.border)
    Column(Modifier.fillMaxWidth().height(190.dp).cardPress().background(colors.surfaceControl)
        .border(line).semantics { selected = active }.clickable(onClick = select).padding(start = Tokens.fib13)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            PixelIcon(page?.entry?.icon ?: "plus")
            Text(title, Modifier.padding(start = Tokens.fib8).weight(1f), style = styles.uiStrong,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            IconButton(onClick = close) { PixelIcon("close", "Close $title", colors.textMuted, small = true) }
        }
        if (page?.image != null) {
            Image(page.image, title, Modifier.height(125.dp))
        } else {
            val excerpt = remember(page, page?.text) {
                page?.preview().orEmpty()
            }
            Text(excerpt, Modifier.padding(end = Tokens.fib13, bottom = Tokens.fib13),
                style = styles.caption, color = colors.textMuted, maxLines = 7, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
fun EmptyTab() {
    val assets = LocalContext.current.assets
    val rows = remember { assets.open("logo/datalith.txt").bufferedReader().use { it.readLines() } }
    val tint = colors.text
    Box(Modifier.fillMaxSize(), Alignment.Center) {
        Canvas(Modifier.size(224.dp).semantics { contentDescription = "Empty Tab" }) {
            val step = size.width / rows.size
            val shades = mapOf('M' to .65f, '1' to .25f, '2' to .4f, 'I' to 1f, '0' to .45f)
            rows.forEachIndexed { y, row ->
                row.forEachIndexed { x, cell ->
                    shades[cell]?.let { drawRect(tint, Offset(x * step, y * step), Size(step, step), .24f * it) }
                }
            }
        }
    }
}

private fun Page.preview(): String {
    val body = text
    if (body != null) {
        if (entry.icon == "todo") return tasks(body, TextKey.ALL, "", TextKey.FILE_ORDER, false, "")
            .rows.take(7).joinToString("\n") { it.description }
        return readableExcerpt(androidx.compose.ui.text.AnnotatedString(body.take(1200)), entry.icon == "base").text
    }
    return note?.paragraphs.orEmpty().asSequence().filterNot { it.rule }.take(8).joinToString("\n") { p ->
        if (p.table.isEmpty()) p.runs.joinToString("") { it.value }
        else p.table.take(4).joinToString("\n") { row -> row.joinToString(" · ") { cell -> cell.joinToString("") { it.value } } }
    }
}

@Composable
fun Modifier.openFromCard(bounds: Rect?): Modifier {
    if (bounds == null || bounds.isEmpty) return this
    val motion = MaterialTheme.motionScheme
    val progress = remember(bounds) { Animatable(0f) }
    LaunchedEffect(bounds) { progress.animateTo(1f, motion.fastSpatialSpec()) }
    return graphicsLayer {
        val remaining = 1f - progress.value
        scaleX = 1f - (1f - bounds.width / size.width) * remaining
        scaleY = scaleX
        translationX = (bounds.center.x - size.width / 2) * remaining
        translationY = (bounds.center.y - size.height / 2) * remaining
        alpha = .6f + .4f * progress.value
    }
}
