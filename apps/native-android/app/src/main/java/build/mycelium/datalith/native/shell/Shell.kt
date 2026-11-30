package build.mycelium.datalith.native.shell

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.*
import build.mycelium.datalith.native.ui.note.*
import build.mycelium.datalith.native.ui.search.*
import build.mycelium.datalith.native.ui.todo.Todo
import build.mycelium.datalith.native.workspace.*
import kotlin.math.roundToInt

@Composable
fun Shell(s: WorkspaceState, vm: Workspace, picker: () -> Unit) {
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(s.error) {
        s.error?.let {
            snackbar.showSnackbar(it)
            vm.dismissError()
        }
    }
    Box(
        Modifier.fillMaxSize()
            .background(colors.bg)
            .statusBarsPadding()
            .displayCutoutPadding()
            .imePadding()
    ) {
        when {
            s.settings -> Title("Settings")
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
            else -> Content(s, vm)
        }
        if (s.sheet != null) VaultSheet(s, vm, picker)
        SnackbarHost(
            snackbar,
            Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 48.dp),
        )
        s.taskUndo?.let { toast ->
            Snackbar(
                Modifier.align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(start = 8.dp, end = 8.dp, bottom = 52.dp),
                action = {
                    TextButton(onClick = { vm.finishTaskUndo(toast, true) }) { Text("Undo") }
                },
            ) {
                Text("Task deleted")
            }
            LaunchedEffect(toast) {
                kotlinx.coroutines.delay(5000)
                vm.finishTaskUndo(toast, false)
            }
        }
        s.undo?.let { toast ->
            Snackbar(
                Modifier.align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(start = 8.dp, end = 8.dp, bottom = 52.dp),
                action = { TextButton(onClick = { vm.finishUndo(toast, true) }) { Text("Undo") } },
            ) {
                Text("Deleted ${toast.path.substringAfterLast('/')}")
            }
            LaunchedEffect(toast) {
                kotlinx.coroutines.delay(5000)
                vm.finishUndo(toast, false)
            }
        }
    }
}

@Composable
private fun Content(s: WorkspaceState, vm: Workspace) {
    val density = LocalDensity.current
    val scroll = key(s.document?.path) { rememberScrollState() }
    val taskList = key(s.vault?.uri, s.document?.path) { rememberLazyListState() }
    var todoEditing by remember { mutableStateOf(false) }
    var horizontal by remember { mutableStateOf<Float?>(null) }
    var vertical by remember { mutableStateOf<Float?>(null) }
    var dock by rememberSaveable { mutableStateOf(true) }
    val tables = remember(s.document?.path) { mutableMapOf<Int, Rect>() }
    var origin by remember { mutableStateOf(Offset.Zero) }
    var barHeight by remember { mutableIntStateOf(0) }
    val drawerProgress = motion(s.drawer, horizontal)
    val searchProgress = motion(s.search, vertical)
    BoxWithConstraints(Modifier.fillMaxSize()) {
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
                            s.sheet == null &&
                            !(todoEditing && WindowInsets.ime.getBottom(density) > 0),
                        with(density) { width.toPx() },
                        wide,
                        { point -> tables.values.any { it.contains(point + origin) } },
                        { point -> wide && dock && point.x < with(density) { dockWidth.toPx() } },
                        {
                            if (s.document?.todo != null) !taskList.canScrollBackward
                            else scroll.value == 0
                        },
                        { horizontal = it },
                        { vertical = it },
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
                            Column(Modifier.fillMaxSize()) {
                                SearchField(s, vm, true)
                                Results(s, vm)
                            }
                        else {
                            if (s.document?.todo != null)
                                key(s.vault?.uri, s.document.path) {
                                    Box(
                                        Modifier.fillMaxSize()
                                            .padding(bottom = with(density) { barHeight.toDp() })
                                    ) {
                                        Todo(s, vm, taskList) { todoEditing = it }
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
                            if (searchProgress > 0f)
                                Box(
                                    Modifier.offset {
                                        IntOffset(
                                            0,
                                            ((searchProgress - 1f) * 48.dp.toPx()).roundToInt(),
                                        )
                                    }
                                ) {
                                    SearchField(s, vm, false)
                                }
                        }
                    }
                }
                if (!wide && drawerProgress > 0f) {
                    Box(
                        Modifier.fillMaxSize()
                            .background(Color.Black.copy(alpha = .32f * drawerProgress))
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
                                IntOffset(((drawerProgress - 1f) * width.toPx()).roundToInt(), 0)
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
                if (s.editor == null) BottomBar(s, vm, wide) { dock = !dock }
                else KeyboardBar(s, vm)
            }
        }
    }
    val ime = WindowInsets.ime.getBottom(density) > 0
    var sawIme by remember(s.search, s.editor != null) { mutableStateOf(false) }
    LaunchedEffect(ime, s.search, s.editor != null) {
        if (ime) sawIme = true
        else if (sawIme) {
            sawIme = false
            if (s.search) vm.search(false) else if (s.editor != null) vm.done()
        }
    }
}
