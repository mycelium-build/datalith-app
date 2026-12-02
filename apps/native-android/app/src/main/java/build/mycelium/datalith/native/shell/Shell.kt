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
import build.mycelium.datalith.core.LayoutClass
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.native.parity.RouteHost
import build.mycelium.datalith.native.parity.ScreenContent
import build.mycelium.datalith.native.parity.ScreenHost
import build.mycelium.datalith.native.parity.SheetHost
import build.mycelium.datalith.native.parity.ToastHost
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.base.*
import build.mycelium.datalith.native.ui.files.*
import build.mycelium.datalith.native.ui.graph.GraphControls
import build.mycelium.datalith.native.ui.note.*
import build.mycelium.datalith.native.ui.search.*
import build.mycelium.datalith.native.ui.todo.Todo
import build.mycelium.datalith.native.workspace.*
import kotlin.math.roundToInt

/**
 * The window: the core's route (first run or vault), its sheet and toasts, and the screens not
 * moved to the core yet around its sidebar ([s], [vm]).
 */
@Composable
fun Shell(
    s: WorkspaceState,
    vm: Workspace,
    shell: ShellView,
    sidebar: SidebarView,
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
        Box((if (vault && !s.settings) Modifier else pane).fillMaxSize()) {
            // Until the preferences are read the route is unknown: no first-run flash.
            if (!shell.loading) RouteHost(shell.route, dispatch, Modifier.background(colors.drawer)) {
                if (s.settings) build.mycelium.datalith.native.ui.settings.Settings(vm)
                else
                    workspacePages.SaveableStateProvider(s.vault?.uri.orEmpty()) {
                        Content(s, vm, shell, sidebar, reported, dispatch)
                    }
            }
        }
        val sheet = shell.sheet
        when {
            sheet != null -> SheetHost(sheet, dispatch, toasts)
            s.sheet != null -> build.mycelium.datalith.native.ui.files.LegacySheet(s, vm, toasts)
            else ->
                Box(pane.fillMaxSize()) {
                    Box(
                        Modifier.align(Alignment.BottomCenter)
                            .navigationBarsPadding()
                            .padding(bottom = if (!vault || s.settings) 8.dp else 56.dp)
                    ) {
                        toasts()
                    }
                }
        }
    }
}

@Composable
private fun Content(
    s: WorkspaceState,
    vm: Workspace,
    shell: ShellView,
    sidebar: SidebarView,
    reported: MutableState<LayoutClass?>,
    dispatch: (Action) -> Unit,
) {
    val density = LocalDensity.current
    val image = build.mycelium.datalith.native.data.isImagePath(s.document?.path.orEmpty())
    val pan = remember(s.vault, s.document?.path) { build.mycelium.datalith.native.ui.ImagePan() }
    val scroll = s.viewport.scroll
    val documentList = s.viewport.list("todo")
    val baseStates = rememberSaveableStateHolder()
    var baseAtTop by remember { mutableStateOf({ true }) }
    val graphCameras = rememberSaveableStateHolder()
    val graph =
        remember(s.vault?.uri, s.document?.path, s.document?.base?.selected?.name, s.search) {
            GraphControls(graphCameras)
        }
    val board =
        remember(
            s.vault?.uri,
            s.document?.path,
            s.document?.base?.selected?.name,
            s.editor != null,
            s.search,
        ) {
            KanbanInteraction()
        }
    val resultsList = key(s.search, s.query) { rememberLazyListState() }
    var fieldBounds by remember { mutableStateOf(Rect.Zero) }
    val ime = WindowInsets.ime.getBottom(density) > 0
    var cellEditor by remember { mutableStateOf<CellEditor?>(null) }
    var todoEditing by remember { mutableStateOf(false) }
    val horizontal = remember { mutableStateOf<Float?>(null) }
    val vertical = remember { mutableStateOf<Float?>(null) }
    val tables = remember(s.document?.path) { mutableMapOf<Int, Rect>() }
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
    var dock by rememberSaveable(autoCollapse) { mutableStateOf(!autoCollapse) }
    // The core's layout class is whether the sidebar is docked: it then has no drawer to open.
    // What shows follows the core, which a parity-walk step may set.
    LaunchedEffect(wide && dock) {
        val layout = if (wide && dock) LayoutClass.WIDE else LayoutClass.COMPACT
        if (reported.value != layout) {
            reported.value = layout
            dispatch(Action.LayoutChanged(layout))
        }
    }
    val docked = shell.layout == LayoutClass.WIDE
    val overlay = !docked
    val sidebarWidth by animateDpAsState(if (docked) dockWidth else 0.dp, label = "Sidebar width")
    val barPadding = if (layout.tabletop) 0.dp else with(density) { barHeight.toDp() }
    Box(
        Modifier.fillMaxSize()
            .onGloballyPositioned {
                shellOrigin = it.positionInWindow()
                maxWidth = with(density) { it.size.width.toDp() }
            }
            .commitOutsideCell(cellEditor)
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
                        s.editor == null &&
                            cellEditor == null &&
                            s.sheet == null &&
                            shell.sheet == null &&
                            (s.search || !todoEditing || !ime),
                        with(density) { width.toPx() },
                        docked,
                        {
                            graph.holding ||
                                graph.finding ||
                                board.holding ||
                                board.editingKey != null
                        },
                        { point ->
                            (image && pan.zoom > 1f) ||
                                board.canPanBack(point + origin) ||
                                tables.values.any { it.contains(point + origin) }
                        },
                        { point -> docked && point.x < with(density) { dockWidth.toPx() } },
                        { point ->
                            if (s.search)
                                fieldBounds.contains(point + origin) &&
                                    !resultsList.canScrollBackward
                            else if (!board.atTop(point + origin)) false
                            else if (s.document?.base != null) baseAtTop()
                            else if (s.document?.todo != null) !documentList.canScrollBackward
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
                                if (s.editor == null) Modifier
                                else Modifier.padding(bottom = barPadding)
                            )
                    ) {
                        if (s.search)
                            Column(
                                Modifier.align(Alignment.TopCenter)
                                    .widthIn(max = 720.dp)
                                    .fillMaxSize()
                                    .padding(bottom = barPadding)
                            ) {
                                Column(
                                    Modifier.onGloballyPositioned {
                                        fieldBounds = it.boundsInRoot()
                                    }
                                ) {
                                    SearchField(s, vm, true)
                                }
                                Results(s, vm, resultsList)
                            }
                        else {
                            if (s.document?.todo != null)
                                key(s.vault?.uri, s.document.path) {
                                    Box(Modifier.fillMaxSize().padding(bottom = barPadding)) {
                                        Todo(s, vm, documentList) { todoEditing = it }
                                    }
                                }
                            else if (s.document?.base != null)
                                baseStates.SaveableStateProvider(
                                    arrayListOf(
                                        s.vault?.uri.orEmpty(),
                                        s.document.path,
                                        s.document.base.selected?.name.orEmpty(),
                                    )
                                ) {
                                    Box(
                                        Modifier.fillMaxSize()
                                            .then(
                                                if (s.editor == null)
                                                    Modifier.padding(bottom = barPadding)
                                                else Modifier
                                            )
                                    ) {
                                        Base(
                                            s,
                                            vm,
                                            { baseAtTop = it },
                                            { rect ->
                                                if (rect == null) tables.remove(-1)
                                                else tables[-1] = rect
                                            },
                                            { cellEditor = it },
                                            board,
                                            graph,
                                            wide,
                                            overlay && drawerVisible,
                                        )
                                    }
                                }
                            else if (image && s.document != null)
                                key(s.vault, s.document.path) {
                                    Box(Modifier.fillMaxSize().padding(bottom = barPadding)) {
                                        build.mycelium.datalith.native.ui.ImageViewer(
                                            s.document.path,
                                            s.readOnly,
                                            vm,
                                            pan,
                                        )
                                    }
                                }
                            else if (s.document != null)
                                key(s.viewport) {
                                    Note(s, vm, scroll) { id, rect ->
                                        if (rect == null) tables.remove(id) else tables[id] = rect
                                    }
                                }
                            else if (s.hint)
                                Text(
                                    if (docked) "Choose a file in the sidebar"
                                    else "Swipe right to open the sidebar",
                                    Modifier.align(Alignment.Center).padding(16.dp),
                                    color = colors.muted,
                                    fontFamily = pixel,
                                    fontSize = 13.sp,
                                )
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
                                    SearchField(s, vm, false)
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
                            .clickable(interactionSource = null, indication = null) {
                                vm.drawer(false)
                            }
                            .semantics { contentDescription = "Close sidebar" }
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
                    if (s.editor != null && (ime || s.document?.base != null)) KeyboardBar(s, vm)
                    else if (!s.search || !ime)
                        BottomBar(
                            s,
                            vm,
                            wide,
                            { graph.fit() },
                            { graph.finding = true },
                            board.currentKey != null,
                            { board.editingKey = board.currentKey },
                        ) {
                            if (s.drawer) vm.drawer(false)
                            dock = !dock
                        }
                }
        }
    }
    var sawIme by
        remember(s.search, s.editor != null, LocalConfiguration.current.orientation, maxWidth) {
            mutableStateOf(false)
        }
    LaunchedEffect(ime, s.search, s.editor != null) {
        if (ime) sawIme = true
        else if (sawIme) {
            sawIme = false
            if (s.editor != null && s.document?.base != null) vm.done()
        }
    }
}
