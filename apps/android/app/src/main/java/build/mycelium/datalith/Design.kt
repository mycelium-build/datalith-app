package build.mycelium.datalith

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.size
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlin.math.round

fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}

private val LocalColors = staticCompositionLocalOf { Colors(false) }
val colors: Colors @Composable get() = LocalColors.current

@Composable
fun DatalithTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val c = remember(dark) { Colors(dark) }
    val scheme = if (dark) darkColorScheme() else lightColorScheme()
    val palette = scheme.copy(
        primary = c.accent, onPrimary = c.textOnAccent,
        primaryContainer = c.tintSoft.compositeOver(c.surface), onPrimaryContainer = c.textLink,
        background = c.surface, onBackground = c.text, surface = c.surface, onSurface = c.text,
        surfaceContainer = c.surfaceControl, surfaceContainerHigh = c.surfaceControl,
        surfaceContainerLow = c.surfaceSidebar, surfaceVariant = c.surfaceSunken,
        onSurfaceVariant = c.textMuted, outline = c.border, outlineVariant = c.hairline,
        secondaryContainer = c.selection, onSecondaryContainer = c.textSelected,
        error = c.danger, onError = c.textOnAccent, scrim = c.scrim,
    )
    val type = Typography(
        headlineSmall = Styles.uiSection, labelLarge = Styles.uiStrong, titleLarge = Styles.uiSection, titleMedium = Styles.uiStrong,
        bodyLarge = Styles.ui, bodyMedium = Styles.uiSecondary, labelMedium = Styles.caption,
    )
    CompositionLocalProvider(LocalColors provides c) {
        MaterialTheme(colorScheme = palette, typography = type, content = content)
    }
}

@Composable
fun PixelIcon(name: String, label: String? = null, tint: Color = LocalContentColor.current, small: Boolean = false) {
    val rows = remember(name) { pixelIcons.getValue(if (name in pixelIcons) name else "file").split('/') }
    val extra = if (LocalDensity.current.fontScale >= 1.4f) 7.dp else 0.dp
    val side = if (small) Tokens.iconSm else Tokens.iconMd
    Canvas(Modifier.size(side + extra).semantics { if (label != null) contentDescription = label }) {
        val step = size.width / 7f
        rows.forEachIndexed { y, row ->
            row.forEachIndexed { x, cell ->
                if (cell != ' ') {
                    val left = round(x * step)
                    val top = round(y * step)
                    drawRect(tint, Offset(left, top),
                        Size(round((x + 1) * step) - left, round((y + 1) * step) - top),
                        alpha = if (cell == 's') .25f else 1f)
                }
            }
        }
    }
}
