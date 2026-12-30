package build.mycelium.datalith

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.draw.shadow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import build.mycelium.datalith.core.Entry

private val barMotion = tween<androidx.compose.ui.unit.IntOffset>(220, easing = CubicBezierEasing(.2f, 0f, 0f, 1f))

class Bars(private val scroll: LazyListState, private val density: Float) : NestedScrollConnection {
    private var distance = 0f
    var visible by mutableStateOf(true)
        private set

    fun show() { distance = 0f; visible = true }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (consumed.y == 0f) return Offset.Zero
        val delta = -consumed.y / density
        distance = if (distance * delta < 0f) delta else distance + delta
        val nearTop = scroll.layoutInfo.orientation == Orientation.Vertical &&
            scroll.firstVisibleItemIndex == 0 && scroll.firstVisibleItemScrollOffset < 8 * density
        when {
            nearTop || distance < -12 || !scroll.canScrollForward -> visible = true
            distance > 24 -> visible = false
        }
        return Offset.Zero
    }
}

@Composable
fun BoxScope.NavigationBars(
    folder: Folder, bars: Bars, navigate: (Entry, Visit) -> Unit, search: () -> Unit, openTabs: (androidx.compose.ui.geometry.Offset) -> Unit,
    addTask: () -> Unit,
) {
    val tabs = folder.ui.tabs
    val tab = tabs.current
    val scroll = tab.scroll
    val page = tab.page
    val inset = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.fib8.roundToPx() }
    val scrolled by remember(scroll, page, inset) {
        derivedStateOf {
            scroll.firstVisibleItemIndex > 0 || (page?.note != null && scroll.firstVisibleItemScrollOffset > inset)
        }
    }
    val top = with(androidx.compose.ui.platform.LocalDensity.current) { (Tokens.barAndroid + Tokens.fib8).roundToPx() }
    androidx.compose.animation.AnimatedVisibility(
        visible = bars.visible && scrolled && page != null && page.entry.icon != "base", modifier = Modifier.align(Alignment.TopCenter),
        enter = slideInVertically(barMotion) { -it } + fadeIn(tween(160)),
        exit = slideOutVertically(barMotion) { -it } + fadeOut(tween(160)),
    ) {
        if (page != null) Box(Modifier.fillMaxWidth().background(colors.surfaceSidebar)
            .statusBarsPadding().heightIn(min = Tokens.barAndroid)
            .padding(start = Tokens.marginAndroid, end = Tokens.fib8),
            contentAlignment = Alignment.CenterStart) {
            if (page.entry.icon == "todo") {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { FileTitle(page.entry, compact = true) }
                    TaskTools(page, addTask)
                }
            } else Box(Modifier.padding(end = Tokens.barAndroid)) { FileTitle(page.entry, compact = true) }
        }
    }
    if (page?.note != null && folder.writable && LocalFind.current.pull == null) {
        androidx.compose.animation.AnimatedVisibility(
            visible = bars.visible, modifier = Modifier.align(Alignment.TopEnd),
            enter = slideInVertically(barMotion) { -it } + fadeIn(tween(160)),
            exit = slideOutVertically(barMotion) { -it } + fadeOut(tween(160)),
        ) {
            IconButton(onClick = {
                val item = scroll.layoutInfo.visibleItemsInfo.firstOrNull { it.offset + it.size > if (scrolled) top else 0 }
                val line = page.note.paragraphs.getOrNull((item?.index ?: 0) - 1)
                val end = line?.end?.coerceAtMost(page.source.length) ?: bodyStart(page.source)
                folder.ui.editing.begin(page, page.source.subSequence(0, end).trimEnd().length)
            },
                Modifier.statusBarsPadding().padding(top = Tokens.fib5, end = Tokens.fib8)) {
                PixelIcon("pen", "Edit note")
            }
        }
    }
    androidx.compose.animation.AnimatedVisibility(
        visible = bars.visible, modifier = Modifier.align(Alignment.BottomCenter),
        enter = slideInVertically(barMotion) { it } + fadeIn(tween(160)),
        exit = slideOutVertically(barMotion) { it } + fadeOut(tween(160)),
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
                IconButton(search) { PixelIcon("search", "Search vault") }
                var origin by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
                IconButton(onClick = { openTabs(origin) }, Modifier.onGloballyPositioned { origin = it.boundsInWindow().center }.semantics { contentDescription = "Open notes" }) {
                    Box(Modifier.size(Tokens.iconMd).border(Tokens.focusWidth, colors.text), Alignment.Center) {
                        val size = with(LocalDensity.current) { styles.caption.fontSize.value.dp.toSp() }
                        Text(tabs.all.size.toString(), style = styles.caption.copy(fontSize = size, lineHeight = size))
                    }
                }
            }
            Spacer(Modifier.width(Tokens.fib8))
            Box(Modifier.size(Tokens.barAndroid)) { CreateButton(false) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Island(content: @Composable RowScope.() -> Unit) {
    HorizontalFloatingToolbar(expanded = true, modifier = Modifier.height(Tokens.barAndroid).shadow(Tokens.fib3, CircleShape),
        contentPadding = PaddingValues((Tokens.barAndroid - Tokens.rowAndroid) / 2),
        colors = FloatingToolbarDefaults.standardFloatingToolbarColors(
        toolbarContainerColor = colors.surfaceControl, toolbarContentColor = colors.text), content = content)
}

@Composable
private fun Arrow(icon: String, label: String, entry: Entry?, pick: (Entry) -> Unit) {
    IconButton(onClick = { entry?.let(pick) }, enabled = entry != null) {
        PixelIcon(icon, label, if (entry == null) colors.textFaint else colors.text, small = true)
    }
}

val Entry.displayTitle: String
    get() = if (icon == "todo" || icon == "base") title.substringBeforeLast('.') else title

@Composable
fun FileTitle(
    entry: Entry, compact: Boolean = false, maxLines: Int = Int.MAX_VALUE,
    menuState: MutableState<Boolean> = remember { mutableStateOf(false) },
) {
    val writer = LocalFiles.current.bases
    var menu by menuState
    Box {
        Box(Modifier.heightIn(min = Tokens.rowAndroid).clickable { writer.finishCell { menu = true } },
            contentAlignment = Alignment.CenterStart) {
            val title = androidx.compose.ui.text.AnnotatedString(entry.displayTitle)
            val style = if (compact) styles.h1 else styles.noteTitle
            Row(horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
                Text(if (LocalItem.current == 0) highlighted(title) else title,
                    Modifier.weight(1f, fill = false).semantics { heading() }, style = style,
                    maxLines = maxLines, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                Box(Modifier.height(with(LocalDensity.current) { style.lineHeight.toDp() }), Alignment.Center) {
                    PixelIcon("chevron-down", "File menu", colors.textMuted, small = true)
                }
            }
        }
        FileMenu(entry, menu) { menu = false }
    }
}

@Composable
fun Modifier.listInsets() = windowInsetsPadding(
    WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)
)

@Composable
fun listBottom() = WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding()

internal fun Modifier.centeredWidth(limit: Dp = 480.dp) =
    fillMaxWidth().wrapContentWidth().widthIn(max = limit).fillMaxWidth()

internal fun gridColumns(width: Dp) =
    ((width + Tokens.fib13) / (180.dp + Tokens.fib13)).toInt().coerceAtLeast(2)

internal val barClearance = Tokens.barAndroid + Tokens.fib34

@Composable
internal fun pageBottom() = listBottom() + barClearance

@Composable
fun ListWithControls(
    modifier: Modifier,
    controlsColor: Color = Color.Transparent,
    controls: @Composable ColumnScope.() -> Unit,
    content: @Composable (Dp) -> Unit,
) {
    var height by remember { mutableIntStateOf(0) }
    Box(modifier) {
        content(with(LocalDensity.current) { height.toDp() })
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().background(controlsColor).onSizeChanged { height = it.height }
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom)), content = controls)
    }
}
