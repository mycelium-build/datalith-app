package build.mycelium.datalith.native.parity

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.Item
import build.mycelium.datalith.core.Suggestion
import build.mycelium.datalith.core.SurfaceId
import build.mycelium.datalith.core.SurfaceView
import build.mycelium.datalith.core.catalog
import build.mycelium.datalith.native.shell.ActionBar
import build.mycelium.datalith.native.shell.LocalWindowLayout
import build.mycelium.datalith.native.theme.colors

// The registry of SurfaceId (architecture §12.7): where and how each surface is presented on
// Android. The core decides what a surface holds; this host only lays it out. A new surface fails
// this build until it is presented here.

/**
 * Draws [surface]. A tap on an item sends [action] (its command; a vault row's surface carries
 * the row's grant), a long press [hold].
 */
@Composable
fun SurfaceHost(
    surface: SurfaceView,
    dispatch: (Action) -> Unit,
    action: (Item) -> Action = Item::command,
    hold: ((Item) -> Action)? = { Action.CommandLongPressed(it.command) },
    suggestions: List<Suggestion> = emptyList(),
    accept: (Suggestion) -> Unit = {},
    extra: @Composable RowScope.() -> Unit = {},
) {
    val tag = Modifier.testTag(surface.surface.key)
    when (surface.surface) {
        SurfaceId.SIDEBAR_TOOLBAR ->
            // Bar glyphs under the tree, within thumb reach, in catalog order.
            Box(tag) {
                ActionBar {
                    for (item in surface.items) ItemView(item, surface.kind, dispatch, action, hold)
                }
            }
        SurfaceId.CONTENT_BAR ->
            // Bar glyphs under the content, within thumb reach, in catalog order; [extra] holds
            // the old screens' own tools (Filter, Sort, a Base's) until their slices.
            Box(tag) {
                ActionBar(if (LocalWindowLayout.current.wide) 560.dp else Dp.Infinity) {
                    for (item in surface.items) ItemView(item, surface.kind, dispatch, action, hold)
                    extra()
                }
            }
        SurfaceId.KEYBOARD_BAR ->
            // Over the keyboard: the editing keys scroll, or the suggestions for the wiki link being
            // typed are drawn where they were; the last group (✓) stays pinned at the end.
            Box(tag) {
                val pinned = surface.items.lastOrNull()?.group
                ActionBar {
                    Row(
                        Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        for (item in surface.items.filter { it.group != pinned })
                            ItemView(item, surface.kind, dispatch, action, hold)
                        for (suggestion in suggestions) SuggestionChip(suggestion, accept)
                    }
                    for (item in surface.items.filter { it.group == pinned })
                        ItemView(item, surface.kind, dispatch, action, hold)
                }
            }
        SurfaceId.SEARCH_BAR ->
            // Beside the search field, at its end.
            Row(tag, verticalAlignment = Alignment.CenterVertically) {
                for (item in surface.items) ItemView(item, surface.kind, dispatch, action, hold)
            }
        SurfaceId.SIDEBAR_HEADER,
        SurfaceId.BASE_HEADER ->
            // Beside the vault name, or the Base view's.
            Row(tag, verticalAlignment = Alignment.CenterVertically) {
                for (item in surface.items) ItemView(item, surface.kind, dispatch, action, hold)
            }
        SurfaceId.FILE_ACTIONS,
        SurfaceId.FOLDER_ACTIONS,
        SurfaceId.TREE_ACTIONS,
        SurfaceId.NEW_ITEM,
        SurfaceId.VAULT_SWITCHER,
        SurfaceId.VAULT_ROW,
        SurfaceId.NO_VAULT,
        SurfaceId.LINK_ACTIONS,
        SurfaceId.TODO_FILTER,
        SurfaceId.TODO_SORT,
        SurfaceId.TODO_TASK,
        // A settings page.s rows are setting rows (SettingControl); it holds no item.
        SurfaceId.SETTINGS_ROOT,
        SurfaceId.SETTINGS_THEME,
        SurfaceId.SETTINGS_FONTS,
        SurfaceId.SETTINGS_LICENCES ->
            // Rows of a sheet or a menu, a hairline between groups.
            Column(tag.fillMaxWidth()) {
                surface.items.forEachIndexed { index, item ->
                    if (index > 0 && surface.items[index - 1].group != item.group)
                        HorizontalDivider(color = colors.hairline)
                    ItemView(item, surface.kind, dispatch, action, hold)
                }
            }
    }
}

/** Each surface's stable key from the catalog: its test tag, as an item's key is its own. */
private val surfaceKeys: Map<SurfaceId, String> by lazy {
    catalog(java.util.Locale.ROOT.toLanguageTag()).surfaces.associate { it.id to it.key }
}

val SurfaceId.key: String
    get() = surfaceKeys.getValue(this)

/**
 * A note suggested for the wiki link being typed: its name, the part matching the query in the
 * accent, and its folder when it is not at the root. A tap puts `[[target]]` in place.
 */
@Composable
private fun SuggestionChip(suggestion: Suggestion, accept: (Suggestion) -> Unit) {
    val name =
        buildAnnotatedString {
            append(suggestion.label)
            suggestion.highlight?.let { range ->
                val start = range.start.toInt().coerceIn(0, suggestion.label.length)
                val end = range.end.toInt().coerceIn(start, suggestion.label.length)
                addStyle(SpanStyle(color = colors.accent, fontWeight = FontWeight.SemiBold), start, end)
            }
        }
    Row(
        Modifier.padding(horizontal = 4.dp)
            .defaultMinSize(minHeight = 48.dp)
            .semantics(mergeDescendants = true) { role = Role.Button }
            .clickable { accept(suggestion) }
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, color = colors.fg, maxLines = 1)
        suggestion.detail?.let { Text(it, color = colors.muted, fontSize = 12.sp, maxLines = 1) }
    }
}
