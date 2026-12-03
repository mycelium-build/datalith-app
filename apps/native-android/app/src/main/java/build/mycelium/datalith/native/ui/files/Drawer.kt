package build.mycelium.datalith.native.ui.files

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.parity.SurfaceHost
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.shell.Tool
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.todo.TodoSheetContent
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import uniffi.datalith_android_ffi.BaseLayout

@Composable
fun ReadOnlyChip() {
    Text(
        "Read only",
        Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = colors.muted,
        fontSize = 12.sp,
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Action(
    label: String,
    icon: Int,
    tint: Color = colors.fg,
    hold: (() -> Unit)? = null,
    click: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(onClick = click, onLongClick = hold)
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon, tint = tint)
        Text(label, color = tint, fontSize = 16.sp)
    }
}

/**
 * The sheets of the screens not moved to the core yet (Bases, todo, links). The core's own sheets
 * are drawn by the registry's `SheetHost`. [toasts] shows the core's toasts above the sheet.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LegacySheet(s: WorkspaceState, vm: Workspace, toasts: @Composable () -> Unit) {
    val clipboard = LocalClipboardManager.current
    val uriHandler = LocalUriHandler.current
    val taskSheet = s.sheet == Sheet.TodoTask
    build.mycelium.datalith.native.shell.AdaptiveSheet(
        onDismissRequest = { if (taskSheet) vm.closeTask() else vm.sheet(null) },
        sheetState =
            rememberModalBottomSheetState(
                skipPartiallyExpanded = true,
                confirmValueChange = { value ->
                    if (value == SheetValue.Hidden && taskSheet) {
                        vm.closeTask()
                        false
                    } else true
                },
            ),
    ) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding()) {
            when (s.sheet) {
                Sheet.BaseViews ->
                    s.document?.base?.let { base ->
                        for (view in base.views) {
                            val icon =
                                when (view.layout) {
                                    BaseLayout.TABLE -> R.drawable.base
                                    BaseLayout.LIST -> R.drawable.menu
                                    BaseLayout.CARDS -> R.drawable.image
                                    BaseLayout.KANBAN -> R.drawable.layout_dashboard
                                    BaseLayout.GRAPH -> R.drawable.graph
                                }
                            Row(
                                Modifier.fillMaxWidth()
                                    .clickable { vm.selectBaseView(view.name) }
                                    .heightIn(min = 48.dp)
                                    .padding(horizontal = 16.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Glyph(icon)
                                Text(view.name, Modifier.weight(1f), color = colors.fg)
                                if (view == base.selected)
                                    Glyph(R.drawable.check, "Selected", colors.accent)
                            }
                        }
                        if (!s.readOnly && base.selected?.layout == BaseLayout.GRAPH)
                            Action("Edit definition", R.drawable.pen) {
                                vm.sheet(null)
                                vm.startEdit(0)
                            }
                    }
                // A kanban card: the board's actions, then the card file's own, from the core.
                Sheet.BaseRow -> {
                    Action("Open", R.drawable.note) { vm.openBaseRow(s.target) }
                    if (!s.readOnly && s.cardGroup != null)
                        Action("Move to ›", R.drawable.arrow_right) { vm.sheet(Sheet.KanbanMove) }
                    val sidebar by vm.sidebar.collectAsState()
                    HorizontalDivider(color = colors.hairline)
                    SurfaceHost(
                        sidebar.fileActions,
                        { action ->
                            vm.sheet(null)
                            vm.dispatch(action)
                        },
                        action = { item ->
                            build.mycelium.datalith.core.Action.RowCommand(s.target, item.command)
                        },
                        hold = null,
                    )
                }
                Sheet.KanbanMove -> {
                    for (group in s.document?.base?.page?.groups.orEmpty()) {
                        val current = group.valueJson == s.cardGroup
                        Action(
                            group.heading.orEmpty(),
                            if (current) R.drawable.check else R.drawable.layout_dashboard,
                        ) {
                            if (current) vm.sheet(null) else vm.moveCard(s.target, group)
                        }
                    }
                }
                Sheet.Link -> {
                    Action("Open", R.drawable.arrow_right) {
                        vm.sheet(null)
                        vm.openLink(s.link, s.wiki, uriHandler::openUri)
                    }
                    Action("Copy link", R.drawable.file) {
                        clipboard.setText(AnnotatedString(s.link))
                        vm.sheet(null)
                    }
                }
                Sheet.TodoTask,
                Sheet.TodoFilter,
                Sheet.TodoSortOrder -> TodoSheetContent(s, vm)
                null -> Unit
            }
            Box(Modifier.align(Alignment.CenterHorizontally).padding(bottom = 8.dp)) { toasts() }
        }
    }
}

@Composable
fun FolderChoices(vaultName: String, folders: List<String>, choose: (String) -> Unit) {
    for (folder in folders) Action(folder.ifEmpty { vaultName }, R.drawable.folder) {
        choose(folder)
    }
}
