package build.mycelium.datalith

import androidx.compose.foundation.*
import build.mycelium.datalith.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.gestures.*
import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import kotlin.math.abs
import kotlin.math.sign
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
fun OpenNotes(tabs: NoteTabs, dismiss: () -> Unit) {
    ModalBottomSheet(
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
                    Box(Modifier.animateItem().swipeToClose(close)) {
                        NoteCard(tab.page, tabs.current === tab, { tabs.select(tab); dismiss() }, close)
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
private fun Modifier.swipeToClose(close: () -> Unit): Modifier {
    var offset by remember { mutableFloatStateOf(0f) }
    var width by remember { mutableIntStateOf(1) }
    var settling by remember { mutableStateOf(false) }
    val flick = with(LocalDensity.current) { 800.dp.toPx() }
    return onSizeChanged { width = it.width }
        .graphicsLayer {
            translationX = offset
            alpha = (1f - abs(offset) / width).coerceIn(0f, 1f)
        }
        .draggable(rememberDraggableState { offset += it }, Orientation.Horizontal,
            enabled = !settling,
            onDragStopped = { speed ->
                val direction = when {
                    abs(speed) >= flick -> speed.sign
                    abs(offset) >= width / 3f -> offset.sign
                    else -> 0f
                }
                settling = true
                try {
                    val motion = if (direction == 0f) spring<Float>(stiffness = Spring.StiffnessMedium)
                        else tween(170, easing = FastOutLinearInEasing)
                    animate(offset, width * direction, animationSpec = motion) { value, _ -> offset = value }
                    if (direction != 0f) close()
                } finally {
                    settling = false
                }
            })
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
