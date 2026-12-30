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
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.font.FontWeight
import kotlin.math.round
import androidx.activity.compose.LocalActivity
import androidx.core.view.WindowCompat
import androidx.core.graphics.drawable.toDrawable
import build.mycelium.datalith.core.ThemePreference

fun rgba(value: UInt): Color {
    fun channel(shift: Int) = (value shr shift and 0xFFu).toInt()
    return Color(channel(24), channel(16), channel(8), channel(0))
}

internal fun contrast(first: Color, second: Color): Float {
    val a = first.luminance() + .05f
    val b = second.luminance() + .05f
    return maxOf(a, b) / minOf(a, b)
}

internal fun Color.readableOn(tint: Color): Color {
    if (contrast(this, tint) >= 4.5f) return this
    if (this == Color(0xffff5257) && contrast(Color(0xffff5a5f), tint) >= 4.5f) return Color(0xffff5a5f)
    val target = if (contrast(Color.Black, tint) > contrast(Color.White, tint)) Color.Black else Color.White
    for (step in 1..9) {
        val candidate = lerp(this, target, step / 10f)
        if (contrast(candidate, tint) >= 4.5f) return candidate
    }
    return target
}

private val LocalColors = staticCompositionLocalOf { Colors(false) }
val colors: Colors @Composable get() = LocalColors.current

@Composable
fun DatalithTheme(content: @Composable () -> Unit) {
    val preferences = remember { Preferences() }
    val dark = when (preferences.appearance.mode) {
        ThemePreference.SYSTEM -> isSystemInDarkTheme()
        ThemePreference.DARK -> true
        ThemePreference.LIGHT -> false
    }
    val activity = LocalActivity.current
    val window = activity?.window
    if (window != null) SideEffect {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        bars.isAppearanceLightStatusBars = !dark
        bars.isAppearanceLightNavigationBars = !dark
    }
    val variant = preferences.variant(dark).variant
    val styles = preferences.typography
    val c = remember(variant, dark) {
        val custom = variant.colors.takeUnless { variant.family == "Datalith" }?.copy(
            textLink = variant.readableLink, textOnAccent = variant.readableOnAccent,
            selection = (variant.colors.selection and 0xffffff00u) or minOf(variant.colors.selection and 255u, 64u))
        Colors(dark, custom)
    }
    if (activity is MainActivity) LaunchedEffect(activity, c.surface) {
        activity.window.setBackgroundDrawable(c.surface.toArgb().toDrawable())
    }
    val scheme = if (dark) darkColorScheme() else lightColorScheme()
    val outline = if (contrast(c.textMuted, c.surfaceControl) >= 3f && contrast(c.textMuted, c.surface) >= 3f)
        c.textMuted else c.text
    val palette = scheme.copy(
        primary = c.accent, onPrimary = c.textOnAccent,
        primaryContainer = c.tintSoft.compositeOver(c.surface), onPrimaryContainer = c.textLink,
        background = c.surface, onBackground = c.text, surface = c.surface, onSurface = c.text,
        surfaceContainer = c.surfaceControl, surfaceContainerHigh = c.surfaceControl,
        surfaceContainerHighest = c.surfaceControl, surfaceContainerLowest = c.surface,
        surfaceContainerLow = c.surfaceSidebar, surfaceVariant = c.surfaceSunken,
        onSurfaceVariant = c.textMuted, outline = outline, outlineVariant = c.text.copy(alpha = .12f),
        secondaryContainer = c.selection, onSecondaryContainer = c.textSelected,
        error = c.danger, onError = c.textOnAccent, scrim = c.scrim,
    )
    val type = Typography(
        fontFamily = styles.uiFont,
        headlineSmall = styles.uiSection, titleLarge = styles.uiSection, titleMedium = styles.uiStrong,
        labelLarge = styles.uiSecondary.copy(fontWeight = FontWeight.Medium),
        bodyLarge = styles.ui, bodyMedium = styles.uiSecondary, bodySmall = styles.caption,
        labelMedium = styles.caption, labelSmall = styles.caption,
    )
    CompositionLocalProvider(LocalColors provides c, LocalPreferences provides preferences,
        LocalStyles provides styles) {
        MaterialTheme(colorScheme = palette, motionScheme = MotionScheme.standard(), typography = type, content = content)
    }
}

@Composable
internal fun SelectionMark(label: String? = null, background: Color = colors.surfaceControl) {
    val tint = when {
        contrast(colors.accent, background) >= 3f -> colors.accent
        contrast(colors.textLink, background) >= 3f -> colors.textLink
        else -> colors.text
    }
    PixelIcon("check", label, tint, small = true)
}

@Composable
fun ConfirmButton(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    FilledIconButton(onClick, modifier = Modifier.size(Tokens.barAndroid), enabled = enabled,
        shapes = IconButtonDefaults.shapes(shape = FloatingActionButtonDefaults.shape)) {
        PixelIcon("check", label)
    }
}

internal val largeInterfaceText: Boolean @Composable get() = LocalDensity.current.fontScale >= 1.3f

@Composable
fun PixelIcon(name: String, label: String? = null, tint: Color = LocalContentColor.current, small: Boolean = false, large: Boolean = false) {
    val rows = remember(name) { pixelIcons.getValue(if (name in pixelIcons) name else "file").split('/') }
    val extra = if (LocalDensity.current.fontScale >= 1.4f) 7.dp else 0.dp
    val side = when { large -> Tokens.iconLg; small -> Tokens.iconSm; else -> Tokens.iconMd }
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
