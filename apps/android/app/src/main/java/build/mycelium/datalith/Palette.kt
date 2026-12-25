package build.mycelium.datalith

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import build.mycelium.datalith.core.*

private val LocalPalette = staticCompositionLocalOf<Palette?> { null }
internal val LocalSquare = staticCompositionLocalOf { false }

@Composable
fun colors(): Palette = LocalPalette.current ?: palette(isSystemInDarkTheme())

internal fun ThemeVariant.readable() = colors.copy(
    textLink = readableLink, textOnAccent = readableOnAccent,
    // Desktop list fills can be opaque, even identical to the foreground (Solarized).
    selection = (colors.selection and 0xffffff00u) or minOf(colors.selection and 255u, 64u),
)

@Composable
internal fun AppTheme(preferences: Preferences, content: @Composable () -> Unit) {
    val dark = preferences.dark(isSystemInDarkTheme())
    val variant = preferences.variant(dark)
    val colors = remember(variant) { variant.readable() }
    val window = LocalActivity.current?.window
    val view = LocalView.current
    if (window != null) {
        SideEffect {
            val controller = WindowCompat.getInsetsController(window, view)
            controller.isAppearanceLightStatusBars = !dark
            controller.isAppearanceLightNavigationBars = !dark
        }
    }
    val shapes = remember(variant.square) {
        val square = RoundedCornerShape(Tokens.radiusNone)
        if (variant.square) Shapes(square, square, square, square, square, square, square, square) else Shapes()
    }
    CompositionLocalProvider(LocalPalette provides colors, LocalSquare provides variant.square) {
        MaterialExpressiveTheme(colorScheme = remember(colors, dark) { colorScheme(colors, dark) },
            shapes = shapes, motionScheme = MotionScheme.standard()) {
            CompositionLocalProvider(LocalTextSelectionColors provides TextSelectionColors(
                rgba(colors.textLink), rgba(colors.selection)), content = content)
        }
    }
}

private fun colorScheme(colors: Palette, dark: Boolean): ColorScheme {
    val surface = rgba(colors.surface)
    val sunken = rgba(colors.surfaceSunken)
    val bar = rgba(colors.surfaceBar)
    val text = rgba(colors.text)
    val accent = rgba(colors.accent)
    val onAccent = rgba(colors.textOnAccent)
    val standard = if (dark) darkColorScheme() else lightColorScheme()
    val tinted = rgba(colors.selection).compositeOver(surface)
    return standard.copy(
        primary = accent, onPrimary = onAccent, primaryContainer = tinted, onPrimaryContainer = text,
        secondary = accent, onSecondary = onAccent, secondaryContainer = tinted, onSecondaryContainer = text,
        tertiary = accent, onTertiary = onAccent, tertiaryContainer = tinted, onTertiaryContainer = text,
        background = surface, onBackground = text, surface = surface, onSurface = text,
        surfaceContainerLowest = surface, surfaceContainerLow = bar, surfaceContainer = bar,
        surfaceContainerHigh = bar, surfaceContainerHighest = sunken, surfaceTint = surface,
        surfaceDim = sunken, surfaceBright = surface, surfaceVariant = sunken, onSurfaceVariant = text,
        inverseSurface = text, inverseOnSurface = surface, inversePrimary = surface,
        outline = rgba(colors.border), outlineVariant = rgba(colors.hairline), error = rgba(colors.danger),
        errorContainer = rgba(colors.danger).copy(alpha = .15f).compositeOver(surface), onErrorContainer = text,
    )
}

@Composable
internal fun DeleteItem(action: () -> Unit) {
    DropdownMenuItem({ Text(text(TextKey.DELETE), color = rgba(colors().text)) }, action,
        leadingIcon = { Pixel("trash", tint = rgba(colors().danger)) })
}

/** A colour of the core's palette, given as 0xRRGGBBAA. */
fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}

@Composable
internal fun destructiveButtonColors() = androidx.compose.material3.ButtonDefaults.textButtonColors(
    contentColor = androidx.compose.material3.MaterialTheme.colorScheme.error)
