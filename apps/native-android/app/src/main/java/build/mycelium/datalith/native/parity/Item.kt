package build.mycelium.datalith.native.parity

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.Item
import build.mycelium.datalith.core.SurfaceKind
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors

// The generic renderer of a catalog Item (architecture §12.3): the only way the app draws a button.
// The core gives the key, label, icon, enabled and marked state; this file decides only how they
// look on a surface of the given kind.

/** What a tap on an item sends: its command, unless its surface carries a row (a vault's). */
fun Item.command(): Action = Action.Command(command)

/**
 * Draws [item] on a surface of [kind]. A tap sends [action]; a long press sends [hold], only on an
 * item the core gives one (`Item.longPress`: New note's offers the other new items), and TalkBack
 * offers it as an action of the core's name.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ItemView(
    item: Item,
    kind: SurfaceKind,
    dispatch: (Action) -> Unit,
    action: (Item) -> Action = Item::command,
    hold: ((Item) -> Action)? = { Action.CommandLongPressed(it.command) },
) {
    val tint =
        if (!item.enabled) colors.faint else if (item.destructive) colors.danger else colors.fg
    Row(
        Modifier.defaultMinSize(48.dp, 48.dp)
            .then(if (kind.showsLabel) Modifier.fillMaxWidth() else Modifier)
            .testTag(item.key)
            .semantics(mergeDescendants = true) {
                contentDescription = item.label
                if (item.marked) selected = true
            }
            .combinedClickable(
                enabled = item.enabled,
                role = Role.Button,
                onLongClickLabel = item.longPress,
                onLongClick =
                    hold?.takeIf { item.longPress != null }?.let { { dispatch(it(item)) } },
                onClick = { dispatch(action(item)) },
            )
            .padding(horizontal = if (kind.showsLabel) 16.dp else 0.dp),
        horizontalArrangement =
            if (kind.showsLabel) Arrangement.spacedBy(12.dp)
            else Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box {
            Glyph(
                item.icon.drawable,
                tint = if (item.enabled && !item.destructive) colors.muted else tint,
                followsText = kind.glyphFollowsText,
            )
            if (item.marked) {
                Box(
                    Modifier.align(Alignment.TopEnd)
                        .offset(3.dp, (-3).dp)
                        .size(6.dp)
                        .background(colors.accent, CircleShape)
                )
            }
        }
        if (kind.showsLabel) {
            Text(
                item.label,
                Modifier.weight(1f),
                color = if (item.enabled) tint else colors.muted,
            )
        }
    }
}
