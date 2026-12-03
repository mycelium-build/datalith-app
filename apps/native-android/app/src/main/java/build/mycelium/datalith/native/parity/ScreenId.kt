package build.mycelium.datalith.native.parity

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.android.R
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.FileRow
import build.mycelium.datalith.core.FileRowKind
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.ShellRoute
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.pixel
import kotlinx.coroutines.delay

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

/** What a screen shows: the core's view of it. */
sealed interface ScreenContent {
    class Sidebar(val view: SidebarView, val opening: Boolean) : ScreenContent

    class NoVault(val route: ShellRoute.NoVault) : ScreenContent
}

@Composable
fun ScreenHost(
    screen: ScreenId,
    content: ScreenContent,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    when (screen) {
        ScreenId.SIDEBAR ->
            (content as? ScreenContent.Sidebar)?.let {
                Sidebar(it.view, it.opening, dispatch, modifier)
            }
        ScreenId.NO_VAULT ->
            (content as? ScreenContent.NoVault)?.let { NoVault(it.route, dispatch, modifier) }
    }
}

/** The first run: the logo, the title and the one action, Open folder. */
@Composable
private fun NoVault(route: ShellRoute.NoVault, dispatch: (Action) -> Unit, modifier: Modifier) {
    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 360.dp).padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Image(
                painterResource(R.drawable.datalith),
                null,
                Modifier.size(64.dp),
                contentScale = ContentScale.Fit,
            )
            Text(
                route.title,
                Modifier.semantics { heading() },
                fontSize = 20.sp,
                fontFamily = pixel,
                color = colors.fg,
            )
            Box(Modifier.border(1.dp, colors.hairline, RoundedCornerShape(10.dp))) {
                SurfaceHost(route.actions, dispatch, hold = null)
            }
        }
    }
}

/**
 * The sidebar: the vault's name and switcher, the tree, the toolbar. A tap opens a file or folds a
 * folder; a long press gives the row's actions, or the root's on empty space; dragging a row onto
 * a folder (or empty space, the root) moves it.
 */
@Composable
private fun Sidebar(
    view: SidebarView,
    opening: Boolean,
    dispatch: (Action) -> Unit,
    modifier: Modifier,
) {
    Column(modifier.fillMaxHeight().background(colors.drawer).testTag("sidebar")) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // The name does what the header's item beside it does (the vault switcher).
            val header = view.header.items.firstOrNull()
            // The name and its badge on one line when they fit; else the badge goes under a name
            // of at most two lines (largest text), and the switcher keeps its place.
            FlowRow(
                Modifier.weight(1f).padding(vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                BasicText(
                    view.vaultName,
                    Modifier.testTag("sidebar.vault_name")
                        .semantics { heading() }
                        .then(
                            if (header == null) Modifier
                            else
                                Modifier.clickable(
                                    enabled = header.enabled,
                                    onClickLabel = header.label,
                                ) {
                                    dispatch(header.command())
                                }
                        ),
                    style = TextStyle(fontFamily = pixel, color = colors.fg, fontSize = 16.sp),
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 2,
                    // Shrinks rather than cut a word, down to half the size.
                    autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = 16.sp),
                )
                view.readOnly?.let {
                    Text(
                        it,
                        Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                        color = colors.muted,
                        fontSize = 12.sp,
                        maxLines = 1,
                    )
                }
            }
            SurfaceHost(view.header, dispatch)
        }
        view.emptyHint?.let {
            Text(
                it,
                Modifier.padding(16.dp),
                fontFamily = pixel,
                color = colors.muted,
                fontSize = 13.sp,
            )
        }
        Tree(view, opening, dispatch, Modifier.fillMaxWidth().weight(1f))
        SurfaceHost(view.toolbar, dispatch)
    }
}

@Composable
private fun Tree(
    view: SidebarView,
    opening: Boolean,
    dispatch: (Action) -> Unit,
    modifier: Modifier,
) {
    val rows = view.rows
    val writable = view.readOnly == null
    val active = remember(rows) { rows.indexOfFirst { it.selected } }
    val scroll = rememberLazyListState(initialFirstVisibleItemIndex = active.coerceAtLeast(0))
    // An opening drawer shows the current file.
    LaunchedEffect(opening) {
        if (!opening || active < 0) return@LaunchedEffect
        val info = scroll.layoutInfo
        if (
            info.visibleItemsInfo.none {
                it.index == active && it.offset >= 0 && it.offset + it.size <= info.viewportEndOffset
            }
        )
            scroll.scrollToItem(active)
    }
    var dragged by remember { mutableStateOf<String?>(null) }
    var position by remember { mutableFloatStateOf(0f) }
    fun target(): String? {
        val item =
            scroll.layoutInfo.visibleItemsInfo.find {
                position >= it.offset && position < it.offset + it.size
            }
        if (item == null)
            return "".takeIf { position >= 0 && position < scroll.layoutInfo.viewportEndOffset }
        val row = rows.getOrNull(item.index) ?: return null
        return row.path.takeIf {
            row.kind == FileRowKind.FOLDER && it != dragged && !it.startsWith("$dragged/")
        }
    }
    val edge = with(LocalDensity.current) { 40.dp.toPx() }
    LaunchedEffect(dragged, position) {
        if (dragged != null) {
            val bottom = scroll.layoutInfo.viewportEndOffset - edge
            val distance =
                if (position < edge) -edge / 4 else if (position > bottom) edge / 4 else 0f
            while (distance != 0f && scroll.scrollBy(distance) != 0f) delay(24)
        }
    }
    val drop = if (dragged != null) target() else null
    Box(
        modifier.clipToBounds().testTag("sidebar.tree").semantics {
            onLongClick {
                dispatch(Action.EmptyTreeLongPressed)
                true
            }
        }
    ) {
        LazyColumn(
            Modifier.fillMaxSize().pointerInput(rows, writable) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val item =
                        scroll.layoutInfo.visibleItemsInfo.find {
                            down.position.y >= it.offset && down.position.y < it.offset + it.size
                        }
                    val path = item?.let { rows.getOrNull(it.index)?.path }
                    val hold = awaitLongPressOrCancellation(down.id) ?: return@awaitEachGesture
                    if (path == null) {
                        dispatch(Action.EmptyTreeLongPressed)
                        return@awaitEachGesture
                    }
                    try {
                        do {
                            val change = awaitPointerEvent(PointerEventPass.Initial).changes.first()
                            change.consume()
                            if (
                                writable &&
                                    (change.position - hold.position).getDistance() >
                                        viewConfiguration.touchSlop
                            )
                                dragged = path
                            position = change.position.y
                            if (!change.pressed) {
                                if (dragged == null) dispatch(Action.RowLongPressed(path))
                                else target()?.let { dispatch(Action.RowDropped(path, it)) }
                            }
                        } while (change.pressed)
                    } finally {
                        dragged = null
                    }
                }
            },
            state = scroll,
        ) {
            items(rows, key = { it.path }) { row ->
                TreeRow(row, view.rowLongPress, row.path == dragged, row.path == drop, dispatch)
            }
        }
        val lifted = rows.firstOrNull { dragged != null && it.path == dragged }
        if (lifted != null) {
            Row(
                Modifier.offset { IntOffset(8.dp.roundToPx(), position.toInt() - 24.dp.roundToPx()) }
                    .shadow(4.dp, RoundedCornerShape(8.dp))
                    .background(colors.drawer)
                    .padding(12.dp)
                    .clearAndSetSemantics {},
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Glyph(lifted.icon.drawable)
                Text(lifted.name, color = colors.fg, fontSize = 16.sp)
            }
        }
    }
}

@Composable
private fun TreeRow(
    row: FileRow,
    longPress: String,
    lifted: Boolean,
    target: Boolean,
    dispatch: (Action) -> Unit,
) {
    val highlighted = row.selected || target
    Row(
        Modifier.fillMaxWidth()
            .testTag("sidebar.row")
            .alpha(if (lifted) .4f else 1f)
            .then(
                if (highlighted)
                    Modifier.background(colors.accent.copy(alpha = .12f)).border(1.dp, colors.accent)
                else Modifier
            )
            .semantics(mergeDescendants = true) {
                if (row.selected) selected = true
                onClick {
                    dispatch(
                        if (row.kind == FileRowKind.FOLDER) Action.FolderToggled(row.path)
                        else Action.FileOpened(row.path)
                    )
                    true
                }
                onLongClick(longPress) {
                    dispatch(Action.RowLongPressed(row.path))
                    true
                }
            }
            .pointerInput(row.path, row.kind) {
                detectTapGestures {
                    dispatch(
                        if (row.kind == FileRowKind.FOLDER) Action.FolderToggled(row.path)
                        else Action.FileOpened(row.path)
                    )
                }
            }
            .heightIn(min = 48.dp)
            .padding(start = (16 + 16 * row.depth.toInt()).dp, end = 16.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Glyph(row.icon.drawable)
        Text(
            row.name,
            fontSize = 16.sp,
            lineHeight = 22.sp,
            color = colors.fg,
            maxLines = if (LocalDensity.current.fontScale >= 1.5f) Int.MAX_VALUE else 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
