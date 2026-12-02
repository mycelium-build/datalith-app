package build.mycelium.datalith.native.shell

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.core.iconPixels
import build.mycelium.datalith.native.data.Document
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.todo.filtered
import build.mycelium.datalith.native.ui.todo.sorted
import build.mycelium.datalith.native.workspace.*
import uniffi.datalith_android_ffi.BaseLayout

/**
 * The side of a 7×7 pixel icon drawn at about [points] dp at the default text size: the core's
 * `icon_pixels`, shared with iOS's `Theme.iconSide`. With [followsText] (content icons) it follows
 * the system text size as text of [points] sp does (Compose's font scaling, non-linear from
 * Android 14); bar glyphs pass false and keep their size, as on iOS. Touch targets never scale.
 */
@Composable
fun pixelIconSide(points: Float = 16f, followsText: Boolean = true): Dp {
    val local = LocalDensity.current
    val density = local.density.takeIf { it > 0f } ?: 1f
    val textScale =
        if (followsText && points > 0f) with(local) { points.sp.toDp().value } / points else 1f
    val pixels = iconPixels(points.toDouble(), density.toDouble(), textScale.toDouble())
    return (pixels.toFloat() / density).dp
}

/**
 * A pixel icon at about [points] dp, snapped to whole pixels per cell ([pixelIconSide]). A content
 * icon follows the text size; pass `followsText = false` for a bar glyph.
 */
@Composable
fun Glyph(
    id: Int,
    label: String? = null,
    tint: Color = colors.muted,
    points: Float = 16f,
    followsText: Boolean = true,
) = Icon(painterResource(id), label, Modifier.size(pixelIconSide(points, followsText)), tint)

/**
 * An icon button. Its glyph keeps a fixed size, as system bar buttons do, since most tools sit in a
 * bar (toolbars, bottom bars, the keyboard bar); a tool inside content (a row, a field, a sheet)
 * passes [followsText] so it scales with the text beside it.
 */

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Tool(
    id: Int,
    label: String,
    enabled: Boolean = true,
    holdLabel: String? = null,
    hold: (() -> Unit)? = null,
    followsText: Boolean = false,
    click: () -> Unit,
) {
    Box(
        Modifier.size(48.dp)
            .clip(CircleShape)
            .semantics { contentDescription = label }
            .combinedClickable(
                onLongClickLabel = holdLabel,
                onLongClick = hold,
                enabled = enabled,
                role = Role.Button,
                onClickLabel = label,
                onClick = click,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Glyph(id, tint = if (enabled) colors.muted else colors.faint, followsText = followsText)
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

// The visible surface is 44dp tall. The row starts 4dp above it for 48dp touch targets.
@Composable
internal fun ActionBar(maxWidth: Dp = Dp.Infinity, content: @Composable RowScope.() -> Unit) {
    val surface = colors.bar
    val border = colors.hairline
    Column(
        Modifier.fillMaxWidth().drawBehind {
            val top = 4.dp.toPx()
            drawRect(surface, Offset(0f, top), Size(size.width, size.height - top))
            drawLine(border, Offset(0f, top), Offset(size.width, top), .5.dp.toPx())
        },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(
            Modifier.widthIn(max = maxWidth).fillMaxWidth().height(48.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
        Spacer(
            Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars.exclude(WindowInsets.ime))
        )
    }
}

internal enum class ContentAction {
    ToggleEditing,
    Share,
    Filter,
    Sort,
    EditDefinition,
    NewCard,
    Fit,
    Find,
}

internal fun Document?.contentActions(readOnly: Boolean): List<ContentAction> =
    when {
        this == null -> emptyList()
        todo != null -> listOf(ContentAction.Filter, ContentAction.Sort)
        base == null && !readOnly && path.endsWith(".md", true) ->
            listOf(ContentAction.ToggleEditing, ContentAction.Share)
        base == null -> listOf(ContentAction.Share)
        base.selected?.layout == BaseLayout.GRAPH -> listOf(ContentAction.Fit, ContentAction.Find)
        readOnly -> emptyList()
        else ->
            buildList {
                if (base.selected?.layout == BaseLayout.KANBAN) add(ContentAction.NewCard)
                if (base.error == null) add(ContentAction.EditDefinition)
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
    val doc = s.document
    ActionBar(if (wide) 560.dp else Dp.Infinity) {
        Tool(R.drawable.arrow_left, "Back", doc != null && s.history.back.isNotEmpty()) {
            vm.history(false)
        }
        Tool(R.drawable.arrow_right, "Forward", doc != null && s.history.forward.isNotEmpty()) {
            vm.history(true)
        }
        if (wide) Tool(R.drawable.sidebar, "Toggle sidebar", click = toggleDock)
        val graphReady = !s.search && doc?.base?.graph?.model?.nodes?.isNotEmpty() == true
        for (action in doc.contentActions(s.readOnly)) {
            when (action) {
                ContentAction.ToggleEditing ->
                    if (s.editor == null)
                        Tool(R.drawable.pen, "Edit") { vm.startEdit(0, showKeyboard = false) }
                    else Tool(R.drawable.eye, "Read", click = vm::done)
                ContentAction.Share ->
                    Tool(R.drawable.share, "Share") { vm.share(context::startActivity) }
                ContentAction.Filter ->
                    TodoTool(R.drawable.funnel, "Filter", s.todoQuery.filtered) {
                        vm.sheet(Sheet.TodoFilter)
                    }
                ContentAction.Sort ->
                    TodoTool(
                        if (s.todoQuery.reverse) R.drawable.arrow_down_a_z
                        else R.drawable.arrow_up_a_z,
                        "Sort",
                        s.todoQuery.sorted,
                    ) {
                        vm.sheet(Sheet.TodoSortOrder)
                    }
                ContentAction.EditDefinition ->
                    Tool(R.drawable.pen, "Edit definition") { vm.startEdit(0) }
                ContentAction.NewCard ->
                    Tool(
                        R.drawable.note_plus,
                        "New card",
                        canAddCard && doc?.base?.page?.groupProperty != null,
                        click = addCard,
                    )
                ContentAction.Fit -> Tool(R.drawable.maximize, "Fit", graphReady, click = fitGraph)
                ContentAction.Find -> Tool(R.drawable.search, "Find", graphReady, click = findNode)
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
