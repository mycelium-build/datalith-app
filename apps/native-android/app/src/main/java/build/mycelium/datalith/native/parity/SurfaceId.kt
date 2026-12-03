package build.mycelium.datalith.native.parity

import androidx.compose.foundation.layout.*
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.Item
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
        SurfaceId.SIDEBAR_HEADER ->
            // Beside the vault name.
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
        SurfaceId.LINK_ACTIONS ->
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
