package build.mycelium.datalith

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import build.mycelium.datalith.core.palette

/** The core's palette for the system appearance, as Material roles. */
@Composable
fun colorScheme(): ColorScheme {
    val dark = isSystemInDarkTheme()
    val colors = palette(dark)
    val background = rgba(colors.background)
    val foreground = rgba(colors.foreground)
    val primary = rgba(colors.primaryBackground)
    val onPrimary = rgba(colors.primaryForeground)
    return if (dark) {
        darkColorScheme(primary = primary, onPrimary = onPrimary, background = background,
            onBackground = foreground, surface = background, onSurface = foreground)
    } else {
        lightColorScheme(primary = primary, onPrimary = onPrimary, background = background,
            onBackground = foreground, surface = background, onSurface = foreground)
    }
}

/** A colour of the core's palette, given as 0xRRGGBBAA. */
private fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}
