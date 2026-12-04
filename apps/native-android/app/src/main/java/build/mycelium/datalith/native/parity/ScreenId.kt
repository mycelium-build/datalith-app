package build.mycelium.datalith.native.parity

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.android.R
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.SettingsPage
import build.mycelium.datalith.core.ReaderBlockKind
import build.mycelium.datalith.core.ReaderView
import build.mycelium.datalith.core.FileRow
import build.mycelium.datalith.core.FileRowKind
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.SearchView
import build.mycelium.datalith.core.ShellRoute
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel
import build.mycelium.datalith.native.workspace.ScrollHold
import kotlinx.coroutines.delay

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

/** What a screen shows: the core's view of it. */
sealed interface ScreenContent {
    class Sidebar(val view: SidebarView, val opening: Boolean) : ScreenContent

    class NoVault(val route: ShellRoute.NoVault) : ScreenContent

    /** The content of the file the core shows (`DocumentView`), with what the shell lends it. */
    class Document(val view: DocumentView, val frame: DocumentFrame) : ScreenContent

    /**
     * The search panel; [active] false is the field alone, the preview a pull draws. The shell
     * lends the list's state and hears where the field is, for its pull gesture.
     */
    class Search(
        val view: SearchView,
        val active: Boolean,
        val list: LazyListState,
        val fieldBounds: (Rect) -> Unit,
    ) : ScreenContent

    /** A page of Settings, from the core.s `SettingsView`. */
    class Settings(val page: SettingsPage) : ScreenContent
}

@Composable
fun ScreenHost(
    screen: ScreenId,
    content: ScreenContent,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    // Its key from the catalog, for the walk and the tests (the sidebar tags its own column).
    val tagged = modifier.testTag(screen.key)
    when (screen) {
        ScreenId.SIDEBAR ->
            (content as? ScreenContent.Sidebar)?.let {
                Sidebar(it.view, it.opening, dispatch, modifier)
            }
        ScreenId.NO_VAULT ->
            (content as? ScreenContent.NoVault)?.let { NoVault(it.route, dispatch, tagged) }
        ScreenId.EMPTY ->
            (content as? ScreenContent.Document)?.let {
                EmptyContent((it.view.body as? DocumentBody.Empty)?.hint, tagged)
            }
        ScreenId.NOTE_READING ->
            (content as? ScreenContent.Document)?.let {
                val reader = (it.view.body as? DocumentBody.NoteReading)?.reader
                if (reader != null) Reader(it.view, reader, it.frame, dispatch, tagged)
            }
        // The note editor, under the same caption (S3): its widget is the shell.s, its text the core.s.
        ScreenId.NOTE_EDITING ->
            (content as? ScreenContent.Document)?.let { Box(tagged.fillMaxSize()) { it.frame.editor() } }
        // The image viewer is the old screen's until S9.
        ScreenId.IMAGE ->
            (content as? ScreenContent.Document)?.let { Box(tagged.fillMaxSize()) { it.frame.image() } }
        ScreenId.TODO ->
            (content as? ScreenContent.Document)?.let {
                val todo = (it.view.body as? DocumentBody.Todo)?.todo
                if (todo != null) TodoList(it.view, todo, it.frame, dispatch, tagged)
            }
        ScreenId.BASE_TABLE,
        ScreenId.BASE_LIST,
        ScreenId.BASE_CARDS,
        ScreenId.BASE_KANBAN,
        ScreenId.BASE_GRAPH ->
            (content as? ScreenContent.Document)?.let {
                val base = (it.view.body as? DocumentBody.Base)?.base
                if (base != null) BaseScreen(it.view, base, it.frame, dispatch, tagged)
            }
        // A Base's definition in the note editor (S6): its text is the core's.
        ScreenId.BASE_DEFINITION ->
            (content as? ScreenContent.Document)?.let { Box(tagged.fillMaxSize()) { it.frame.editor() } }
        ScreenId.SETTINGS_ROOT,
        ScreenId.SETTINGS_THEME,
        ScreenId.SETTINGS_FONTS,
        ScreenId.SETTINGS_LICENCES ->
            (content as? ScreenContent.Settings)?.let { SettingsPageView(it.page, dispatch, tagged) }
        ScreenId.SEARCH ->
            (content as? ScreenContent.Search)?.let {
                SearchPanel(
                    it.view,
                    it.active,
                    dispatch,
                    it.list,
                    it.fieldBounds,
                    if (it.active) tagged else modifier,
                )
            }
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

/** Between the folders of the file's path in its caption, as on the desktop. */
private const val CRUMB = " › "

/**
 * The folder the file is in (the core's caption: none at the vault's root, never the file's name,
 * which the title gives), small and muted at the top of the content as on the desktop and iOS, with
 * the read-only chip of a read-only vault.
 */
@Composable
internal fun DocumentCaption(view: DocumentView) {
    val folder = view.caption
    if (folder == null && view.readOnly == null) return
    val crumbs = remember(folder) { folder?.split('/')?.joinToString(CRUMB) }
    Row(
        Modifier.fillMaxWidth().padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        crumbs?.let {
            Text(it, Modifier.weight(1f, fill = false), fontSize = 13.sp, color = colors.muted)
        }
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
}

/** A file in editing: its caption, then its name, as iOS keeps it in its title bar. */
@Composable
internal fun EditingHeader(view: DocumentView) {
    DocumentCaption(view)
    Text(
        view.title,
        Modifier.fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            .testTag("documentTitle")
            .semantics { heading() },
        color = colors.fg,
        fontFamily = fonts.headings,
        fontSize = 20.sp,
        maxLines = 1,
        overflow = TextOverflow.MiddleEllipsis,
    )
}

/** No file open: the hint toward the sidebar, for the first launches. */
@Composable
private fun EmptyContent(hint: String?, modifier: Modifier) {
    Box(modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
        hint?.let {
            Text(
                it,
                color = colors.muted,
                fontFamily = pixel,
                fontSize = 13.sp,
            )
        }
    }
}

/**
 * A note in reading (spec §3.8, §5.2, §5.13): the caption, the properties card and the blocks in
 * the core's order, as on the desktop and iOS (a note without an H1 is titled with its name), at
 * most 680 dp wide (720 on an expanded window). The text is selectable: a long press selects and
 * offers Copy. A long press on a link is the link sheet's alone: the text under the finger is not
 * selectable while it is on the link.
 */
@Composable
private fun Reader(
    view: DocumentView,
    reader: ReaderView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    modifier: Modifier,
) {
    val context =
        ReaderContext(
            reader,
            dispatch,
            frame.loadImage,
            frame.tableBounds,
            frame.anchor,
        )
    val expanded =
        build.mycelium.datalith.native.shell.LocalWindowLayout.current.width ==
            androidx.compose.material3.windowsizeclass.WindowWidthSizeClass.Expanded
    val hold = frame.hold
    HeldScroll(frame.scroll, hold)
    Column(
        modifier
            .fillMaxSize()
            .pointerInput(hold) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    hold.target = null
                }
            }
            .verticalScroll(frame.scroll),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.widthIn(max = if (expanded) 720.dp else 680.dp).fillMaxWidth()) {
            DocumentCaption(view)
            SelectionContainer {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    val titled =
                        reader.blocks.any { it.kind == ReaderBlockKind.HEADING && it.level == 1u }
                    if (!titled)
                        Text(
                            view.title,
                            Modifier.padding(vertical = 8.dp).semantics { heading() },
                            color = colors.fg,
                            fontFamily = fonts.headings,
                            fontSize = 24.sp,
                            lineHeight = 32.sp,
                        )
                    if (reader.properties.isNotEmpty() || reader.propertiesError != null)
                        PropertiesCard(context)
                    for (block in reader.blocks) ReaderBlockView(block, context)
                    reader.placeholder?.let { placeholder ->
                        Text(
                            placeholder,
                            Modifier.fillMaxWidth().padding(vertical = 24.dp).readerTaps(
                                context.editable
                            ) { _, count ->
                                dispatch(Action.ReaderTapped(0u, null, 0u, count.toUInt()))
                            },
                            color = colors.muted,
                            fontFamily = fonts.reading,
                            fontSize = 16.sp,
                            textAlign = TextAlign.Center,
                        )
                    }
                    Spacer(Modifier.height(64.dp))
                }
            }
        }
    }
}

/**
 * The place ← → or a relaunch restores, kept as the images load, until the reader is touched. Its
 * own scope: the touch that ends it recomposes nothing else, so that touch's tap still lands.
 */
@Composable
private fun HeldScroll(scroll: androidx.compose.foundation.ScrollState, hold: ScrollHold) {
    val target = hold.target ?: return
    LaunchedEffect(scroll, target) {
        snapshotFlow { scroll.maxValue }
            .collect { max ->
                val at = minOf(target, max)
                if (scroll.value != at) scroll.scrollTo(at)
            }
    }
}

/** Each screen's stable key from the catalog: its test tag. */
private val screenKeys: Map<ScreenId, String> by lazy {
    build.mycelium.datalith.core.catalog(java.util.Locale.ROOT.toLanguageTag()).screens.associate {
        it.id to it.key
    }
}

val ScreenId.key: String
    get() = screenKeys.getValue(this)
