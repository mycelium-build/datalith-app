package build.mycelium.datalith.native.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.theme.colors

/** Align the visual center of a 16sp task label to its checkbox, even when the label wraps. */
@Composable
fun RowScope.taskLabelAlignment(): Modifier {
    val baselineToCenter = with(LocalDensity.current) { 5.5.sp.roundToPx() }
    return Modifier.alignBy { it[FirstBaseline] - baselineToCenter }
}

/**
 * A task checkbox. Its box wraps the check glyph, a content icon that follows the system text size
 * (core `icon_pixels`, as iOS's `Theme.checkbox`), with a fixed inset; the touch target is at least
 * 48 dp and never limits the box.
 */
@Composable
fun RowScope.TaskCheckbox(checked: Boolean, enabled: Boolean, label: String, toggle: () -> Unit) {
    val shape = RoundedCornerShape(4.dp)
    val color = when {
        !enabled -> colors.faint
        checked -> colors.accent
        else -> colors.muted
    }
    Box(
        Modifier.alignBy { it.measuredHeight / 2 }
            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
            .semantics { contentDescription = label }
            .toggleable(value = checked, enabled = enabled, role = Role.Checkbox) { toggle() },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(pixelIconSide() + 4.dp)
                .border(1.dp, color, shape)
                .background(if (checked) color else Color.Transparent, shape),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) Glyph(R.drawable.check, tint = colors.bg)
        }
    }
}
