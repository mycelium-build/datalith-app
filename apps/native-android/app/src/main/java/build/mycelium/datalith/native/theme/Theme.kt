package build.mycelium.datalith.native.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.data.DisplayMode
import uniffi.datalith_android_ffi.ThemeVariant

class Palette(variant: ThemeVariant) {
    private val tokens = variant.colors

    fun token(name: String) = Color(tokens.getValue(name))

    val bg = token("background")
    val fg = token("foreground")
    val accent = token("primary.background")
    val success = token("success.background")
    val warning = token("warning.background")
    val info = token("info.background")
    val danger = token("danger.background")
    val muted = fg.copy(alpha = .55f)
    val faint = fg.copy(alpha = .22f)
    val hairline = fg.copy(alpha = .10f)
    val bar = lerp(bg, fg, .06f).copy(alpha = .92f)
    val drawer = token("sidebar.background")
}

val LocalPalette = staticCompositionLocalOf<Palette> { error("Datalith theme missing") }
val colors: Palette
    @Composable get() = LocalPalette.current
val pixel =
    FontFamily(
        Font(R.font.pixeloid, loadingStrategy = FontLoadingStrategy.Async),
        Font(R.font.pixeloid_bold, FontWeight.Bold, loadingStrategy = FontLoadingStrategy.Async),
    )

fun Family.resolve(role: FontRole): FontFamily =
    when (effective(role)) {
        Family.Pixel -> pixel
        Family.Serif -> FontFamily.Serif
        Family.Mono -> FontFamily.Monospace
        else -> FontFamily.SansSerif
    }

data class DocumentFonts(
    val chrome: FontFamily,
    val reading: FontFamily,
    val headings: FontFamily,
    val code: FontFamily,
)

fun Appearance.fonts(v: ThemeVariant): DocumentFonts {
    fun resolve(role: FontRole) = font(v, role).resolve(role)
    return DocumentFonts(
        resolve(FontRole.Interface),
        resolve(FontRole.Reading),
        resolve(FontRole.Headings),
        resolve(FontRole.Code),
    )
}

val LocalFonts = staticCompositionLocalOf<DocumentFonts> { error("Datalith fonts missing") }
val fonts: DocumentFonts
    @Composable get() = LocalFonts.current
val LocalAppearance = compositionLocalOf<Appearance> { error("Settings missing") }

@Composable
fun Appearance.isDark() =
    when (mode) {
        DisplayMode.System -> isSystemInDarkTheme()
        DisplayMode.Light -> false
        DisplayMode.Dark -> true
    }

@Composable
fun DatalithTheme(appearance: Appearance, content: @Composable () -> Unit) {
    val dark = appearance.isDark()
    val variant = appearance.slot(dark)
    val p = remember(variant) { Palette(variant) }
    val docFonts = appearance.fonts(variant)
    val scheme =
        remember(p, dark) {
            (if (dark) darkColorScheme() else lightColorScheme()).copy(
                primary = p.accent,
                onPrimary = p.token("primary.foreground"),
                primaryContainer = p.drawer,
                onPrimaryContainer = p.fg,
                secondary = p.accent,
                onSecondary = p.token("primary.foreground"),
                secondaryContainer = p.token("secondary.background"),
                onSecondaryContainer = p.fg,
                surfaceTint = p.accent,
                background = p.bg,
                surface = p.bg,
                onSurface = p.fg,
                onBackground = p.fg,
                surfaceVariant = p.drawer,
                onSurfaceVariant = p.token("muted.foreground"),
                surfaceContainerLowest = p.bg,
                surfaceContainerLow = p.drawer,
                surfaceContainer = p.drawer,
                surfaceContainerHigh = p.drawer,
                surfaceContainerHighest = p.token("muted.background"),
                outline = p.token("border"),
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
        LocalAppearance provides appearance,
        LocalContentColor provides p.fg,
    ) {
        MaterialTheme(colorScheme = scheme, typography = typography, content = content)
    }
}
