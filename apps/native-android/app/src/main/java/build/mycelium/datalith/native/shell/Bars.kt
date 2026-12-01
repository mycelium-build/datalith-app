package build.mycelium.datalith.native.shell

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.todo.filtered
import build.mycelium.datalith.native.ui.todo.sorted
import build.mycelium.datalith.native.workspace.*

@Composable
fun Glyph(id: Int, label: String? = null, tint: Color = colors.muted) =
    Icon(painterResource(id), label, Modifier.size(16.dp), tint)

@Composable
fun Tool(id: Int, label: String, enabled: Boolean = true, click: () -> Unit) {
    Box(
        Modifier.size(48.dp)
            .clip(CircleShape)
            .clickable(
                enabled = enabled,
                role = Role.Button,
                onClickLabel = label,
                onClick = click,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Glyph(id, label, if (enabled) colors.muted else colors.faint)
    }
}

@Composable
fun BarSurface(content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().background(colors.bar)) {
        HorizontalDivider(thickness = .5.dp, color = colors.hairline)
        content()
        Spacer(
            Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars.exclude(WindowInsets.ime))
        )
    }
}

@Composable
fun BottomBar(
    s: WorkspaceState,
    vm: Workspace,
    wide: Boolean,
    fitGraph: () -> Unit,
    findNode: () -> Unit,
    canAddCard: Boolean,
    addCard: () -> Unit,
    toggleDock: () -> Unit,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val reader =
        !s.drawer && s.document != null && s.document.todo == null && s.document.base == null
    BarSurface {
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            Row(
                Modifier.widthIn(max = if (wide) 560.dp else Dp.Infinity).fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Tool(R.drawable.arrow_left, "Back", !s.drawer && s.history.back.isNotEmpty()) {
                    vm.history(false)
                }
                Tool(
                    R.drawable.arrow_right,
                    "Forward",
                    !s.drawer && s.history.forward.isNotEmpty(),
                ) {
                    vm.history(true)
                }
                if (wide) Tool(R.drawable.menu, "Toggle sidebar", click = toggleDock)
                val todo = !s.drawer && s.document?.todo != null
                val base = !s.drawer && s.document?.base != null
                if (
                    base &&
                        s.document?.base?.selected?.layout ==
                            uniffi.datalith_android_ffi.BaseLayout.GRAPH
                ) {
                    val available =
                        !s.search && s.document.base.graph?.model?.nodes?.isNotEmpty() == true
                    Tool(R.drawable.maximize, "Fit", available, fitGraph)
                    Tool(R.drawable.search, "Find", available, findNode)
                } else if (base) {
                    if (
                        !s.readOnly &&
                            s.document?.base?.selected?.layout ==
                                uniffi.datalith_android_ffi.BaseLayout.KANBAN
                    )
                        Tool(
                            R.drawable.note,
                            "New card",
                            canAddCard && s.document.base.page?.groupProperty != null,
                            addCard,
                        )
                    if (!s.readOnly && s.document?.base?.error == null)
                        Tool(R.drawable.pen, "Edit definition") { vm.startEdit(0) }
                } else if (todo) {
                    TodoTool(R.drawable.funnel, "Filter", s.todoQuery.filtered) {
                        vm.sheet(Sheet.TodoFilter)
                    }
                    TodoTool(
                        if (s.todoQuery.reverse) R.drawable.arrow_down_a_z
                        else R.drawable.arrow_up_a_z,
                        "Sort",
                        s.todoQuery.sorted,
                    ) {
                        vm.sheet(Sheet.TodoSortOrder)
                    }
                } else if (
                    !s.readOnly &&
                        (s.drawer ||
                            !build.mycelium.datalith.native.data.isImagePath(
                                s.document?.path.orEmpty()
                            ))
                ) {
                    val browse = s.drawer || s.document == null
                    Tool(R.drawable.note, "New note") { vm.name(FileAction.Note, "") }
                    if (browse)
                        Tool(R.drawable.folder, "New folder") { vm.name(FileAction.Folder, "") }
                    else
                        Tool(R.drawable.file, "Rename") {
                            vm.name(FileAction.Rename, s.document!!.path)
                        }
                }
                if (reader) Tool(R.drawable.share, "Share") { vm.share(context::startActivity) }
                if (wide && !s.readOnly && !s.drawer && s.document != null) {
                    if (
                        base ||
                            todo ||
                            build.mycelium.datalith.native.data.isImagePath(s.document.path)
                    )
                        Tool(R.drawable.note, "New note") { vm.name(FileAction.Note, "") }
                    Tool(R.drawable.folder, "New folder") { vm.name(FileAction.Folder, "") }
                }
                if (!wide && (s.drawer || s.document == null))
                    Tool(R.drawable.gear, "Settings") { vm.settings() }
            }
        }
    }
}

@Composable
private fun TodoTool(id: Int, label: String, active: Boolean, click: () -> Unit) {
    Box(Modifier.semantics { if (active) stateDescription = "Active" }) {
        Tool(id, label, click = click)
        if (active)
            Spacer(
                Modifier.align(Alignment.TopEnd)
                    .padding(top = 11.dp, end = 10.dp)
                    .size(6.dp)
                    .background(colors.accent, CircleShape)
            )
    }
}

@Composable
fun KeyboardBar(s: WorkspaceState, vm: Workspace) {
    BarSurface {
        if (s.suggestions.isNotEmpty())
            Row(Modifier.horizontalScroll(rememberScrollState())) {
                s.suggestions.forEach {
                    Text(
                        it,
                        Modifier.padding(4.dp)
                            .background(
                                colors.hairline,
                                androidx.compose.foundation.shape.RoundedCornerShape(8.dp),
                            )
                            .clickable { vm.suggest(it) }
                            .padding(10.dp),
                        color = colors.accent,
                        fontSize = 14.sp,
                    )
                }
            }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val yaml = s.document?.base != null
                if (yaml) {
                    Tool(R.drawable.arrow_right, "Indent") { vm.indent(false) }
                    Tool(R.drawable.arrow_left, "Outdent") { vm.indent(true) }
                }
                for (command in
                    if (yaml) listOf("- ", ": ") else listOf("B", "I", "Link", "[[", "- [ ]")) {
                    Box(
                        Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp).clickable {
                            when (command) {
                                "B" -> vm.format("**", "**")
                                "I" -> vm.format("*", "*")
                                "Link" -> vm.format("[", "]()")
                                "[[" -> vm.insert("[[")
                                "- [ ]" -> vm.insert("- [ ] ")
                                else -> vm.insert(command)
                            }
                        },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(command, fontSize = 15.sp, color = colors.muted)
                    }
                }
                if (!yaml) {
                    Tool(R.drawable.arrow_right, "Indent") { vm.indent(false) }
                    Tool(R.drawable.arrow_left, "Outdent") { vm.indent(true) }
                }
            }
            Tool(R.drawable.check, "Done") { vm.done() }
        }
    }
}
