package build.mycelium.datalith.native.shell

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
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
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.base.*
import build.mycelium.datalith.native.ui.files.*
import build.mycelium.datalith.native.ui.graph.GraphControls
import build.mycelium.datalith.native.ui.note.*
import build.mycelium.datalith.native.ui.search.*
import build.mycelium.datalith.native.ui.todo.Todo
import build.mycelium.datalith.native.workspace.*
import kotlin.math.roundToInt

@Composable
fun Shell(s: WorkspaceState, vm: Workspace, picker: () -> Unit) {
    val workspacePages = rememberSaveableStateHolder()
    Box(
        Modifier.fillMaxSize()
            .background(colors.bg)
            .statusBarsPadding()
            .displayCutoutPadding()
            .imePadding()
    ) {
        when {
            s.settings -> build.mycelium.datalith.native.ui.settings.Settings(vm)
            s.failedVault != null ->
                Column(Modifier.fillMaxSize().background(colors.drawer).padding(16.dp)) {
                    Text(
                        "Can't open ${s.failedVault.name}",
                        fontFamily = pixel,
                        color = colors.fg,
                        fontSize = 18.sp,
                    )
                    TextButton(onClick = picker) { Text("Choose again") }
                    TextButton(
                        onClick = {
                            vm.sheet(Sheet.Remove, s.failedVault.uri)
                            vm.remove()
                        }
                    ) {
                        Text("Remove")
                    }
                }
            s.vault == null ->
                if (!s.loading)
                    Column(
                        Modifier.align(Alignment.Center),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        Image(
                            painterResource(R.drawable.datalith),
                            null,
                            Modifier.size(64.dp),
                            contentScale = ContentScale.Fit,
                        )
                        Text("Datalith", fontSize = 20.sp, fontFamily = pixel, color = colors.fg)
                        Button(onClick = picker) { Text("Open folder", fontSize = 16.sp) }
                    }
            else -> workspacePages.SaveableStateProvider(s.vault.uri) { Content(s, vm) }
        }
        if (s.sheet != null) VaultSheet(s, vm, picker)
        if (s.sheet == null)
            ToastHost(
                vm.toasts,
                Modifier.align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(bottom = if (s.vault == null || s.settings) 8.dp else 56.dp),
            )
    }
}

@Composable
private fun Content(s: WorkspaceState, vm: Workspace) {
    val density = LocalDensity.current
    val image = build.mycelium.datalith.native.data.isImagePath(s.document?.path.orEmpty())
    val pan = remember(s.vault, s.document?.path) { build.mycelium.datalith.native.ui.ImagePan() }
    val scroll = key(s.document?.path) { rememberScrollState() }
    val documentList =
        key(s.vault?.uri, s.document?.path, s.document?.base?.selected?.name) {
            rememberLazyListState()
        }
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
    var dock by rememberSaveable { mutableStateOf(true) }
    val tables = remember(s.document?.path) { mutableMapOf<Int, Rect>() }
    var origin by remember { mutableStateOf(Offset.Zero) }
    var barHeight by remember { mutableIntStateOf(0) }
    val drawerProgress = motion(s.drawer, horizontal)
    val searchProgress = motion(s.search, vertical)
    val drawerVisible by remember(drawerProgress) { derivedStateOf { drawerProgress.value > 0f } }
    val searchVisible by remember(searchProgress) { derivedStateOf { searchProgress.value > 0f } }
    val initialWidth = LocalConfiguration.current.screenWidthDp.dp
    var maxWidth by remember(density) { mutableStateOf(initialWidth) }
    Box(
        Modifier.fillMaxSize()
            .onSizeChanged { maxWidth = with(density) { it.width.toDp() } }
            .commitOutsideCell(cellEditor)
    ) {
        val wide = maxWidth >= 600.dp
        val dockWidth = 320.dp
        val width = minOf(maxWidth * .85f, 360.dp)
        Box(Modifier.fillMaxSize()) {
            Box(
                Modifier.fillMaxSize()
                    .then(
                        if (s.editor == null) Modifier
                        else Modifier.padding(bottom = with(density) { barHeight.toDp() })
                    )
                    .onGloballyPositioned { origin = it.positionInRoot() }
                    .clipToBounds()
                    .workspaceGestures(
                        s.drawer,
                        s.search,
                        s.editor == null &&
                            cellEditor == null &&
                            s.sheet == null &&
                            (s.search || !todoEditing || !ime),
                        with(density) { width.toPx() },
                        wide,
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
                        { point -> wide && dock && point.x < with(density) { dockWidth.toPx() } },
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
                    if (wide && dock)
                        Drawer(
                            s,
                            vm,
                            Modifier.navigationBarsPadding()
                                .padding(bottom = 48.dp)
                                .width(dockWidth),
                        )
                    Box(Modifier.weight(1f).fillMaxHeight()) {
                        if (s.search)
                            Column(
                                Modifier.fillMaxSize()
                                    .padding(bottom = with(density) { barHeight.toDp() })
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
                                    Box(
                                        Modifier.fillMaxSize()
                                            .padding(bottom = with(density) { barHeight.toDp() })
                                    ) {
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
                                                    Modifier.padding(
                                                        bottom = with(density) { barHeight.toDp() }
                                                    )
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
                                            !wide && drawerVisible,
                                        )
                                    }
                                }
                            else if (image && s.document != null)
                                key(s.vault, s.document.path) {
                                    Box(
                                        Modifier.fillMaxSize()
                                            .padding(bottom = with(density) { barHeight.toDp() })
                                    ) {
                                        build.mycelium.datalith.native.ui.ImageViewer(
                                            s.document.path,
                                            s.readOnly,
                                            vm,
                                            pan,
                                        )
                                    }
                                }
                            else if (s.document != null)
                                Note(s, vm, scroll) { id, rect ->
                                    if (rect == null) tables.remove(id) else tables[id] = rect
                                }
                            else if (s.hint)
                                Text(
                                    "Swipe right for your files",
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
                if (!wide && drawerVisible) {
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
                    Drawer(
                        s,
                        vm,
                        Modifier.navigationBarsPadding()
                            .padding(bottom = 48.dp)
                            .offset {
                                IntOffset(
                                    ((drawerProgress.value - 1f) * width.toPx()).roundToInt(),
                                    0,
                                )
                            }
                            .width(width),
                    )
                }
            }
            Box(
                Modifier.align(Alignment.BottomCenter).onGloballyPositioned {
                    barHeight = it.size.height
                }
            ) {
                if (s.editor != null) KeyboardBar(s, vm)
                else if (!s.search || !ime)
                    BottomBar(
                        s,
                        vm,
                        wide,
                        dock,
                        { graph.fit() },
                        { graph.finding = true },
                        board.currentKey != null,
                        { board.editingKey = board.currentKey },
                    ) {
                        dock = !dock
                    }
            }
        }
    }
    var sawIme by remember(s.search, s.editor != null) { mutableStateOf(false) }
    LaunchedEffect(ime, s.search, s.editor != null) {
        if (ime) sawIme = true
        else if (sawIme) {
            sawIme = false
            if (s.editor != null) vm.done()
        }
    }
}
