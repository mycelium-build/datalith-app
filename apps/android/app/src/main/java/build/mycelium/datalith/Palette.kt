package build.mycelium.datalith

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import build.mycelium.datalith.core.Palette
import build.mycelium.datalith.core.palette

/** The core's palette for the system appearance. */
@Composable
fun colors(): Palette = palette(isSystemInDarkTheme())

/** The palette as the Material roles the design system maps. */
@Composable
fun colorScheme(): ColorScheme {
    val colors = colors()
    val surface = rgba(colors.surface)
    val text = rgba(colors.text)
    val accent = rgba(colors.accent)
    val onAccent = rgba(colors.textOnAccent)
    val standard = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()
    val tinted = rgba(colors.selection).compositeOver(surface)
    return standard.copy(
        primary = accent, onPrimary = onAccent, background = surface, onBackground = text,
        surface = surface, onSurface = text, surfaceContainer = rgba(colors.surfaceSunken),
        surfaceContainerHigh = surface, surfaceContainerHighest = rgba(colors.surfaceSunken), secondaryContainer = tinted,
        onSecondaryContainer = text, onSurfaceVariant = text, surfaceTint = surface,
    )
}

/** A colour of the core's palette, given as 0xRRGGBBAA. */
fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}

@Composable
internal fun destructiveButtonColors() = androidx.compose.material3.ButtonDefaults.textButtonColors(
    contentColor = androidx.compose.material3.MaterialTheme.colorScheme.error)
