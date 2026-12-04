package build.mycelium.datalith.native.shell

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.theme.*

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

