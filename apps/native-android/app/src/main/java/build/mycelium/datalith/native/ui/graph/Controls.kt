package build.mycelium.datalith.native.ui.graph

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
import uniffi.datalith_android_ffi.GraphClass
import uniffi.datalith_android_ffi.GraphNode

@Composable
internal fun GraphLegend(entries: List<GraphClass>, compact: Boolean, modifier: Modifier, touched: () -> Unit) {
    var expanded by rememberSaveable(compact) { mutableStateOf(!compact) }
    val shape = RoundedCornerShape(6.dp)
    Box(
        modifier.padding(8.dp).sizeIn(minWidth = 48.dp, minHeight = 48.dp).clickable(
            onClickLabel = if (expanded) "Collapse legend" else "Expand legend"
        ) {
            touched()
            expanded = !expanded
        },
        contentAlignment = Alignment.TopEnd,
    ) {
        Column(
            Modifier.widthIn(max = 200.dp)
                .background(colors.bg.copy(alpha = .9f), shape)
                .border(.5.dp, colors.hairline, shape)
                .heightIn(max = 200.dp)
                .verticalScroll(rememberScrollState())
                .padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (!expanded) Glyph(R.drawable.menu, "Legend")
            else
                entries.forEach { entry ->
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Spacer(
                            Modifier.size(7.dp)
                                .background(entry.color.color(colors.accent), CircleShape)
                        )
                        Text(entry.name, color = colors.fg, fontSize = 12.sp)
                    }
                }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FindNode(nodes: List<GraphNode>, close: () -> Unit, choose: (Int) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val matches =
        remember(nodes, query) {
            val term = query.trim()
            nodes.indices
                .filter { nodes[it].label.contains(term, ignoreCase = true) }
                .sortedWith(
                    compareBy<Int> {
                            val label = nodes[it].label
                            when {
                                label.equals(term, ignoreCase = true) -> 0
                                label.startsWith(term, ignoreCase = true) -> 1
                                else -> 2
                            }
                        }
                        .thenBy(String.CASE_INSENSITIVE_ORDER) { nodes[it].label }
                        .thenBy { nodes[it].path }
                )
        }
    ModalBottomSheet(
        onDismissRequest = close,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = colors.bg,
        scrimColor = Color.Black.copy(alpha = .32f),
        shape = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp),
        dragHandle = {
            BottomSheetDefaults.DragHandle(width = 32.dp, height = 4.dp, color = colors.faint)
        },
    ) {
        OutlinedTextField(
            query,
            { query = it },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).focusRequester(focus),
            label = { Text("Find node") },
            leadingIcon = { Glyph(R.drawable.search) },
        )
        LaunchedEffect(Unit) { focus.requestFocus() }
        LazyColumn(
            Modifier.fillMaxWidth().imePadding(),
            contentPadding = PaddingValues(vertical = 8.dp),
        ) {
            if (matches.isEmpty())
                item { Text("No matching files", Modifier.padding(16.dp), color = colors.muted) }
            items(matches, key = { nodes[it].path }) { i ->
                Column(
                    Modifier.fillMaxWidth()
                        .clickable { choose(i) }
                        .heightIn(min = 52.dp)
                        .padding(horizontal = 16.dp, vertical = 6.dp),
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(nodes[i].label, color = colors.fg, fontSize = 16.sp)
                    Text(nodes[i].path, color = colors.muted, fontSize = 12.sp)
                }
            }
        }
    }
}
