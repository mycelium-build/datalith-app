package build.mycelium.datalith.native.theme

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.TextUnit
import build.mycelium.datalith.android.R
import build.mycelium.datalith.core.FontFace
import build.mycelium.datalith.core.ThemeColors
import build.mycelium.datalith.core.ThemeView

/** A core colour (`0xRRGGBBAA`) as Compose takes it. */
fun color(rgba: UInt): Color = Color(((rgba shl 24) or (rgba shr 8)).toInt())

/** The core's resolved tokens (`ThemeView.colors`), under the names the screens use. */
class Palette(val tokens: ThemeColors) {
    val bg = color(tokens.background)
    val fg = color(tokens.foreground)
    val accent = color(tokens.primary)
    val success = color(tokens.success)
    val warning = color(tokens.warning)
    val info = color(tokens.info)
    val danger = color(tokens.danger)
    val muted = color(tokens.mutedForeground)
    val faint = color(tokens.faint)
    val hairline = color(tokens.hairline)
    val bar = color(tokens.bar)
    val drawer = color(tokens.sidebar)

    val border = color(tokens.border)
    val primaryForeground = color(tokens.primaryForeground)
    val secondary = color(tokens.secondary)
    val mutedSurface = color(tokens.muted)
    val link = color(tokens.link)
}

val LocalPalette = staticCompositionLocalOf<Palette> { error("Datalith theme missing") }
val colors: Palette
    @Composable get() = LocalPalette.current
val pixel =
    FontFamily(
        Font(R.font.pixeloid, loadingStrategy = FontLoadingStrategy.Async),
        Font(R.font.pixeloid_bold, FontWeight.Bold, loadingStrategy = FontLoadingStrategy.Async),
    )

/** One of the five families (§11) as Compose draws it. */
val FontFace.family: FontFamily
    get() =
        when (this) {
            FontFace.SANS -> FontFamily.SansSerif
            FontFace.SERIF -> FontFamily.Serif
            FontFace.MONO -> FontFamily.Monospace
            FontFace.PIXELOID -> pixel
        }

data class DocumentFonts(
    val chrome: FontFamily,
    val reading: FontFamily,
    val headings: FontFamily,
    val code: FontFamily,
)

val LocalFonts = staticCompositionLocalOf<DocumentFonts> { error("Datalith fonts missing") }
val fonts: DocumentFonts
    @Composable get() = LocalFonts.current

/** The heading scale of the theme, per cent of the body text by level 1 to 6. */
val LocalHeadingScale = staticCompositionLocalOf { listOf(175, 138, 113, 113, 113, 113) }

/** A heading of [level] over a body text of [body], as the theme scales it. */
@Composable
fun headingSize(level: Int, body: TextUnit): TextUnit {
    val scale = LocalHeadingScale.current
    return body * (scale.getOrElse((level - 1).coerceAtLeast(0)) { 100 } / 100f)
}

@Composable
fun DatalithTheme(theme: ThemeView, content: @Composable () -> Unit) {
    val dark = theme.dark
    val p = remember(theme.colors) { Palette(theme.colors) }
    val docFonts =
        remember(theme.fonts) {
            DocumentFonts(
                theme.fonts.`interface`.family,
                theme.fonts.reading.family,
                theme.fonts.headings.family,
                theme.fonts.code.family,
            )
        }
    val scheme =
        remember(p, dark) {
            (if (dark) darkColorScheme() else lightColorScheme()).copy(
                primary = p.accent,
                onPrimary = p.primaryForeground,
                primaryContainer = p.drawer,
                onPrimaryContainer = p.fg,
                secondary = p.accent,
                onSecondary = p.primaryForeground,
                secondaryContainer = p.secondary,
                onSecondaryContainer = p.fg,
                surfaceTint = p.accent,
                background = p.bg,
                surface = p.bg,
                onSurface = p.fg,
                onBackground = p.fg,
                surfaceVariant = p.drawer,
                onSurfaceVariant = p.muted,
                surfaceContainerLowest = p.bg,
                surfaceContainerLow = p.drawer,
                surfaceContainer = p.drawer,
                surfaceContainerHigh = p.drawer,
                surfaceContainerHighest = p.mutedSurface,
                outline = p.border,
                outlineVariant = p.hairline,
                error = p.danger,
                inverseSurface = p.fg,
                inverseOnSurface = p.bg,
                inversePrimary = p.bg,
            )
        }
    val typography =
        remember(docFonts.chrome) {
            val t = Typography()
            t.copy(
                bodyLarge = t.bodyLarge.copy(fontFamily = docFonts.chrome),
                bodyMedium = t.bodyMedium.copy(fontFamily = docFonts.chrome),
                bodySmall = t.bodySmall.copy(fontFamily = docFonts.chrome),
                labelLarge = t.labelLarge.copy(fontFamily = docFonts.chrome),
                labelMedium = t.labelMedium.copy(fontFamily = docFonts.chrome),
                labelSmall = t.labelSmall.copy(fontFamily = docFonts.chrome),
                titleLarge = t.titleLarge.copy(fontFamily = docFonts.chrome),
                titleMedium = t.titleMedium.copy(fontFamily = docFonts.chrome),
                titleSmall = t.titleSmall.copy(fontFamily = docFonts.chrome),
            )
        }
    CompositionLocalProvider(
        LocalPalette provides p,
        LocalFonts provides docFonts,
        LocalHeadingScale provides theme.headingScale.map { it.toInt() },
        LocalContentColor provides p.fg,
    ) {
        MaterialTheme(colorScheme = scheme, typography = typography, content = content)
    }
}
