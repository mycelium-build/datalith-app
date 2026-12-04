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
import build.mycelium.datalith.native.theme.*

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

/** The graph's Fit and Find (its screen is the old one until S7), after the core's content bar. */
@Composable
fun RowScope.LegacyContentTools(
    graphShown: Boolean,
    graphReady: Boolean,
    fitGraph: () -> Unit,
    findNode: () -> Unit,
) {
    if (!graphShown) return
    Tool(R.drawable.maximize, "Fit", graphReady, click = fitGraph)
    Tool(R.drawable.search, "Find", graphReady, click = findNode)
}
