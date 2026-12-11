package build.mycelium.datalith

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import build.mycelium.datalith.core.palette

/** The core's palette for the system appearance, as the Material roles the design system maps. */
@Composable
fun colorScheme(): ColorScheme {
    val dark = isSystemInDarkTheme()
    val colors = palette(dark)
    val surface = rgba(colors.surface)
    val text = rgba(colors.text)
    val accent = rgba(colors.accent)
    val onAccent = rgba(colors.textOnAccent)
    return if (dark) {
        darkColorScheme(primary = accent, onPrimary = onAccent, background = surface,
            onBackground = text, surface = surface, onSurface = text)
    } else {
        lightColorScheme(primary = accent, onPrimary = onAccent, background = surface,
            onBackground = text, surface = surface, onSurface = text)
    }
}

/** A colour of the core's palette, given as 0xRRGGBBAA. */
private fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}
