package build.mycelium.datalith.native.shell

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.BarsView
import build.mycelium.datalith.core.BaseBody
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.KeyboardBarView
import build.mycelium.datalith.core.LayoutClass
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.SettingsPageId
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.native.app.Words
import build.mycelium.datalith.native.parity.EditingHeader
import build.mycelium.datalith.native.parity.DocumentFrame
import build.mycelium.datalith.native.parity.DocumentHost
import build.mycelium.datalith.native.parity.RouteHost
import build.mycelium.datalith.native.parity.ScreenContent
import build.mycelium.datalith.native.parity.ScreenHost
import build.mycelium.datalith.native.parity.SheetHost
import build.mycelium.datalith.native.parity.SurfaceHost
import build.mycelium.datalith.native.parity.TapAnchor
import build.mycelium.datalith.native.parity.ToastHost
import build.mycelium.datalith.native.parity.VaultLoadingLine
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.*
import build.mycelium.datalith.native.ui.graph.BaseGraph
import build.mycelium.datalith.native.ui.graph.GraphHold
import build.mycelium.datalith.native.ui.note.*
import build.mycelium.datalith.native.workspace.*
import kotlin.math.roundToInt
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.debounce

/**
 * The window: the core's route (first run or vault), its sheet and toasts, and the screens not
 * moved to the core yet around its sidebar ([s], [vm]).
 */
@Composable
fun Shell(
    s: ShellState,
    vm: ShellModel,
    shell: ShellView,
    sidebar: SidebarView,
    document: DocumentView,
    bars: BarsView,
    keyboard: KeyboardBarView,
    dispatch: (Action) -> Unit,
) {
    val workspacePages = rememberSaveableStateHolder()
    val windowLayout = LocalWindowLayout.current
    val hinge = windowLayout.hinge?.bounds
    val density = LocalDensity.current
    var shellTop by remember { mutableFloatStateOf(0f) }
    val pane =
        when {
            windowLayout.book && hinge != null ->
                Modifier.padding(start = with(density) { hinge.right.toDp() })
            windowLayout.tabletop && hinge != null ->
                Modifier.height(with(density) { (hinge.top - shellTop).coerceAtLeast(0f).toDp() })
            else -> Modifier
        }
    val toasts: @Composable () -> Unit = { ToastHost(shell.toasts, dispatch) }
    // The layout class last reported, across vaults: a vault's screens restarting must not
    // report it again over one the core set itself (a parity-walk state).
    val reported = remember { mutableStateOf<LayoutClass?>(null) }
    Box(
        Modifier.fillMaxSize()
            .background(colors.bg)
            .statusBarsPadding()
            .displayCutoutPadding()
            .imePadding()
            .onGloballyPositioned { shellTop = it.positionInWindow().y }
    ) {
        val vault = shell.route == build.mycelium.datalith.core.ShellRoute.Vault
        val settings = shell.settings.lastOrNull()
        Box((if (vault && settings == null) Modifier else pane).fillMaxSize()) {
            // Until the preferences are read the route is unknown: no first-run flash.
            if (!shell.loading) RouteHost(shell.route, dispatch, Modifier.background(colors.drawer)) {
                if (settings != null) SettingsScreen(settings, dispatch)
                else
                    workspacePages.SaveableStateProvider(s.vault.orEmpty()) {
                        Content(s, vm, shell, sidebar, document, bars, keyboard, reported, dispatch)
                    }
            }
        }
        val sheet = shell.sheet
        when {
            sheet != null -> SheetHost(sheet, dispatch, toasts)
            else ->
                Box(pane.fillMaxSize()) {
                    Box(
                        Modifier.align(Alignment.BottomCenter)
                            .navigationBarsPadding()
                            .padding(bottom = if (!vault || settings != null) 8.dp else 56.dp)
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            // The step a vault being opened is at, until it is ready.
                            shell.vaultLoading?.let { VaultLoadingLine(it) }
                            toasts()
                        }
                    }
                }
        }
    }
}

@OptIn(FlowPreview::class)
@Composable
private fun Content(
    s: ShellState,
    vm: ShellModel,
    shell: ShellView,
    sidebar: SidebarView,
    document: DocumentView,
    bars: BarsView,
    keyboard: KeyboardBarView,
    reported: MutableState<LayoutClass?>,
    dispatch: (Action) -> Unit,
) {
    val density = LocalDensity.current
    val image = document.body is DocumentBody.Image
    val app = LocalContext.current.applicationContext as build.mycelium.datalith.native.app.DatalithApp
    // A note or a Base's definition in editing: the core's editor (S3, S6).
    val noteEditing =
        document.body is DocumentBody.NoteEditing || document.body is DocumentBody.BaseDefinition
    val editing = noteEditing
    val editor = remember { EditorHolder() }
    val pan = remember(s.vault, document.visit) { build.mycelium.datalith.native.ui.ImagePan() }
    val scroll = s.viewport.scroll
    val documentList = s.viewport.list("todo")
    val graphHold = remember { GraphHold() }
    val search by app.store.search.collectAsState()
    val resultsList = key(s.search) { rememberLazyListState() }
    var fieldBounds by remember { mutableStateOf(Rect.Zero) }
    val ime = WindowInsets.ime.getBottom(density) > 0
    var todoEditing by remember { mutableStateOf(false) }
    val horizontal = remember { mutableStateOf<Float?>(null) }
    val vertical = remember { mutableStateOf<Float?>(null) }
    val tables = remember(document.visit) { mutableMapOf<Int, Rect>() }
    var origin by remember { mutableStateOf(Offset.Zero) }
    var barHeight by remember { mutableIntStateOf(0) }
    val drawerProgress = motion(s.drawer, horizontal)
    val searchProgress = motion(s.search, vertical)
    val drawerVisible by remember(drawerProgress) { derivedStateOf { drawerProgress.value > 0f } }
    val searchVisible by remember(searchProgress) { derivedStateOf { searchProgress.value > 0f } }
    val layout = LocalWindowLayout.current
    val wide = layout.wide
    var shellOrigin by remember { mutableStateOf(Offset.Zero) }
    val bounds = layout.hinge?.bounds
    val bookWidth = with(density) { ((bounds?.left ?: 0) - shellOrigin.x).coerceAtLeast(0f).toDp() }
    val hingeEnd = with(density) { ((bounds?.right ?: 0) - shellOrigin.x).coerceAtLeast(0f).toDp() }
    val topHeight = with(density) { ((bounds?.top ?: 0) - shellOrigin.y).coerceAtLeast(0f).toDp() }
    val dockWidth =
        when {
            layout.book -> bookWidth
            layout.width == WindowWidthSizeClass.Medium -> 300.dp
            else -> 320.dp
        }
    val initialWidth = LocalConfiguration.current.screenWidthDp.dp
    var maxWidth by remember(density) { mutableStateOf(initialWidth) }
    val autoCollapse =
        !layout.book &&
            layout.width == WindowWidthSizeClass.Medium &&
            density.fontScale >= 1.5f &&
            maxWidth - dockWidth < 360.dp
    // A wide window docks the sidebar (the core then has no drawer, and its bar a sidebar toggle);
    // a medium one at the largest text keeps the drawer. What shows follows the core, which a
    // parity-walk step may set.
    val dockable = wide && !autoCollapse
    LaunchedEffect(dockable) {
        val layout = if (dockable) LayoutClass.WIDE else LayoutClass.COMPACT
        if (reported.value != layout) {
            reported.value = layout
            dispatch(Action.LayoutChanged(layout))
        }
    }
    val docked = shell.layout == LayoutClass.WIDE && !shell.sidebarHidden
    val overlay = !docked
    val sidebarWidth by animateDpAsState(if (docked) dockWidth else 0.dp)
    val barPadding = if (layout.tabletop) 0.dp else with(density) { barHeight.toDp() }
    val anchor = remember(document.visit) { TapAnchor() }
    fun frame(view: DocumentView) =
        DocumentFrame(
            scroll = scroll,
            hold = s.viewport.hold,
            loadImage = vm::image,
            tableBounds = { id, rect -> if (rect == null) tables.remove(id) else tables[id] = rect },
            anchor = anchor,
            editor = {
                val start =
                    (view.body as? DocumentBody.NoteEditing)?.editor
                        ?: (view.body as? DocumentBody.BaseDefinition)?.editor
                start?.let { NoteEditor(it, editor, scroll, anchor) { EditingHeader(view) } }
            },
            todoList = documentList,
            todoTyping = { todoEditing = it },
            bottom = barPadding,
            viewport = s.viewport,
            baseList = s.viewport.list("rows"),
            cardHeld = { graphHold.holding = it },
            cover = { path, width -> vm.cover(path, width) },
            graph = { id ->
                // The core hands the session over before the update that names it.
                val session = remember(id) { app.core.graph()?.takeIf { it.id() == id } }
                session?.let {
                    BaseGraph(it, s.viewport, graphHold, overlay && drawerVisible, dispatch)
                }
            },
            image = {
                view.path?.let { path ->
                    Box(Modifier.fillMaxSize().padding(bottom = barPadding)) {
                        build.mycelium.datalith.native.ui.ImageViewer(
                            path,
                            (view.body as? DocumentBody.Image)?.unavailable.orEmpty(),
                            s.readOnly,
                            vm,
                            pan,
                        )
                    }
                }
            },
        )
    Box(
        Modifier.fillMaxSize()
            .onGloballyPositioned {
                shellOrigin = it.positionInWindow()
                maxWidth = with(density) { it.size.width.toDp() }
            }
    ) {
        val width = minOf(maxWidth * .85f, 360.dp)
        Box(Modifier.fillMaxSize()) {
            Box(
                Modifier.then(
                        if (layout.tabletop && !drawerVisible) Modifier.height(topHeight)
                        else Modifier.fillMaxHeight()
                    )
                    .fillMaxWidth()
                    .onGloballyPositioned { origin = it.positionInRoot() }
                    .clipToBounds()
                    .workspaceGestures(
                        s.drawer,
                        s.search,
                        !editing &&
                            shell.sheet == null &&
                            (s.search || !todoEditing || !ime),
                        with(density) { width.toPx() },
                        docked,
                        { graphHold.holding },
                        { point ->
                            (image && pan.zoom > 1f) ||
                                tables.values.any { it.contains(point + origin) }
                        },
                        { point -> docked && point.x < with(density) { dockWidth.toPx() } },
                        { point ->
                            if (s.search)
                                fieldBounds.contains(point + origin) &&
                                    !resultsList.canScrollBackward
                            else if (document.body is DocumentBody.Base)
                                !s.viewport.list("rows").canScrollBackward
                            else if (document.body is DocumentBody.Todo)
                                !documentList.canScrollBackward
                            else if (image) pan.zoom == 1f && pan.offset.y >= 0f
                            else scroll.value == 0
                        },
                        { horizontal.value = it },
                        { vertical.value = it },
                        vm::drawer,
                        { if (s.search != it) vm.search(it) },
                    )
            ) {
                Row(Modifier.fillMaxSize()) {
                    if (layout.book || sidebarWidth > 0.dp) {
                        Box(
                            Modifier.width(if (layout.book) hingeEnd else sidebarWidth)
                                .clipToBounds()
                        ) {
                            if (sidebarWidth > 0.dp)
                                ScreenHost(
                                    ScreenId.SIDEBAR,
                                    ScreenContent.Sidebar(sidebar, false),
                                    dispatch,
                                    Modifier.requiredWidth(dockWidth),
                                )
                        }
                    }
                    Box(
                        Modifier.weight(1f)
                            .fillMaxHeight()
                            .then(
                                if (!editing) Modifier
                                else Modifier.padding(bottom = barPadding)
                            )
                    ) {
                        if (s.search)
                            ScreenHost(
                                ScreenId.SEARCH,
                                ScreenContent.Search(search, true, resultsList) { fieldBounds = it },
                                dispatch,
                                Modifier.align(Alignment.TopCenter)
                                    .widthIn(max = 720.dp)
                                    .fillMaxSize()
                                    .padding(bottom = barPadding),
                            )
                        else {
                            // The visit these screens were set up for (its view, a todo list or a
                            // Base read here): nothing for the frame before they are.
                            if (document.visit == s.visit)
                                key(document.visit) {
                                    DocumentHost(document, frame(document), dispatch)
                                }
                            if (searchVisible)
                                Box(
                                    Modifier.offset {
                                        IntOffset(
                                            0,
                                            ((searchProgress.value - 1f) * 48.dp.toPx())
                                                .roundToInt(),
                                        )
                                    }
                                ) {
                                    ScreenHost(
                                        ScreenId.SEARCH,
                                        ScreenContent.Search(search, false, resultsList) {},
                                        dispatch,
                                    )
                                }
                        }
                    }
                }
                if (overlay && drawerVisible) {
                    Box(
                        Modifier.fillMaxSize()
                            .drawBehind {
                                drawRect(Color.Black, alpha = .32f * drawerProgress.value)
                            }
                            .clickable(interactionSource = null, indication = null) { // parity-allow: drawer-scrim
                                vm.drawer(false)
                            }
                            .semantics { contentDescription = Words.shell.closeSidebar }
                    )
                    ScreenHost(
                        ScreenId.SIDEBAR,
                        ScreenContent.Sidebar(sidebar, s.drawer),
                        dispatch,
                        Modifier.offset {
                                IntOffset(
                                    ((drawerProgress.value - 1f) * width.toPx()).roundToInt(),
                                    0,
                                )
                            }
                            .width(width),
                    )
                }
            }
            if (!overlay || !drawerVisible)
                Box(
                    Modifier.align(Alignment.BottomCenter)
                        .padding(start = if (layout.book) hingeEnd else sidebarWidth)
                        .onGloballyPositioned { barHeight = it.size.height }
                ) {
                    if (noteEditing && keyboard.visible)
                        SurfaceHost(
                            keyboard.bar,
                            { action ->
                                if (action is Action.Command)
                                    editor.command(app, keyboard.generation, action.id)
                            },
                            hold = null,
                            suggestions = keyboard.suggestions,
                            accept = { editor.accept(keyboard.generation, it.target) },
                        )
                    else if (bars.visible && (!s.search || !ime))
                        SurfaceHost(bars.bar, dispatch)
                }
        }
    }
    var sawIme by
        remember(s.search, editing, LocalConfiguration.current.orientation, maxWidth) {
            mutableStateOf(false)
        }
    // Where the visit is left, once scrolling settles: the core hands it back on ← → and relaunch.
    LaunchedEffect(s.visit, s.viewport) {
        val visit = s.visit
        val viewport = s.viewport
        snapshotFlow { viewport.snapshot() }
            .debounce(300)
            .collect { vm.reportViewport(visit, it) }
    }
    LaunchedEffect(ime, s.search) {
        if (ime) sawIme = true else if (sawIme) sawIme = false
    }
}

/** The top page of Settings (`ShellView.settings`), drawn from the core's `SettingsView`. */
@Composable
private fun SettingsScreen(page: SettingsPageId, dispatch: (Action) -> Unit) {
    val app = LocalContext.current.applicationContext as build.mycelium.datalith.native.app.DatalithApp
    val view by app.store.settings.collectAsState(context = kotlinx.coroutines.Dispatchers.Main)
    val shown = view.pages.firstOrNull { it.page == page } ?: return
    val screen =
        when (page) {
            SettingsPageId.ROOT -> ScreenId.SETTINGS_ROOT
            SettingsPageId.THEME -> ScreenId.SETTINGS_THEME
            SettingsPageId.FONTS -> ScreenId.SETTINGS_FONTS
            SettingsPageId.LICENCES -> ScreenId.SETTINGS_LICENCES
        }
    ScreenHost(screen, ScreenContent.Settings(shown), dispatch, Modifier.fillMaxSize())
}
