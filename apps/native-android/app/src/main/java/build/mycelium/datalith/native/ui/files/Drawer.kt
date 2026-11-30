package build.mycelium.datalith.native.ui.files

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.*
import uniffi.datalith_android_ffi.EntryKind

@Composable
fun Drawer(s: WorkspaceState, vm: Workspace, modifier: Modifier) {
    Column(modifier.fillMaxHeight().background(colors.drawer)) {
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = 52.dp)
                .clickable { vm.sheet(Sheet.Vaults) }
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                s.vault?.name.orEmpty(),
                Modifier.weight(1f),
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 16.sp,
            )
            Glyph(R.drawable.chevron_down, "Switch vault")
        }
        val scroll = rememberLazyListState()
        val active = s.rows.indexOfFirst { it.entry.path == s.document?.path }
        LaunchedEffect(active, s.drawer) { if (active >= 0) scroll.scrollToItem(active) }
        LazyColumn(state = scroll) {
            items(s.rows, key = { it.entry.path }) { row ->
                val e = row.entry
                val folder = e.kind == EntryKind.FOLDER
                val selected = e.path == s.document?.path
                Row(
                    Modifier.fillMaxWidth()
                        .background(
                            if (selected) colors.accent.copy(alpha = .12f) else Color.Transparent
                        )
                        .clickable { if (folder) vm.expand(e.path) else vm.open(e.path) }
                        .heightIn(min = 44.dp)
                        .padding(
                            start = (16 + 16 * row.depth).dp,
                            end = 16.dp,
                            top = 6.dp,
                            bottom = 6.dp,
                        ),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (folder)
                        Glyph(
                            if (e.path in s.expanded) R.drawable.chevron_down
                            else R.drawable.chevron_right
                        )
                    Glyph(
                        when (e.kind) {
                            EntryKind.FOLDER -> R.drawable.folder
                            EntryKind.NOTE -> R.drawable.note
                            EntryKind.BASE -> R.drawable.base
                            EntryKind.TODO -> R.drawable.todo
                            else -> R.drawable.file
                        }
                    )
                    Text(
                        e.name,
                        fontSize = 16.sp,
                        lineHeight = 22.sp,
                        color = colors.fg,
                        maxLines = if (LocalDensity.current.fontScale >= 1.5f) Int.MAX_VALUE else 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun VaultSheet(s: WorkspaceState, vm: Workspace, picker: () -> Unit) {
    ModalBottomSheet(
        onDismissRequest = { vm.sheet(null) },
        containerColor = colors.bg,
        shape = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp),
        scrimColor = Color.Black.copy(alpha = .32f),
        dragHandle = {
            BottomSheetDefaults.DragHandle(width = 32.dp, height = 4.dp, color = colors.faint)
        },
    ) {
        if (s.sheet == Sheet.Remove)
            Text(
                "Remove from recents",
                Modifier.fillMaxWidth().clickable { vm.remove() }.padding(16.dp),
                fontSize = 16.sp,
            )
        else {
            s.recents.forEach { recent ->
                Row(
                    Modifier.fillMaxWidth()
                        .combinedClickable(
                            onClick = {
                                vm.sheet(null)
                                vm.openVault(recent.uri)
                            },
                            onLongClick = { vm.sheet(Sheet.Remove, recent.uri) },
                        )
                        .heightIn(min = 52.dp)
                        .padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Glyph(R.drawable.folder)
                    Text(recent.name, fontSize = 16.sp, color = colors.fg)
                }
            }
            Row(
                Modifier.fillMaxWidth()
                    .clickable {
                        vm.sheet(null)
                        picker()
                    }
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Glyph(R.drawable.folder_open)
                Text("Open folder…", fontSize = 16.sp, color = colors.fg)
            }
        }
    }
}
