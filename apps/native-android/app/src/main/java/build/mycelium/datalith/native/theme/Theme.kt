package build.mycelium.datalith.native.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import build.mycelium.datalith.android.R
import org.json.JSONObject

data class Palette(
    val bg: Color,
    val fg: Color,
    val accent: Color,
    val success: Color,
    val warning: Color,
    val info: Color,
) {
    val muted
        get() = fg.copy(alpha = .55f)

    val faint
        get() = fg.copy(alpha = .22f)

    val hairline
        get() = fg.copy(alpha = .10f)

    val bar
        get() = lerp(bg, fg, .06f).copy(alpha = .92f)

    val drawer
        get() = lerp(bg, fg, .03f)
}

val LocalPalette = staticCompositionLocalOf<Palette> { error("Datalith theme missing") }
val colors: Palette
    @Composable get() = LocalPalette.current
val pixel = FontFamily(Font(R.font.pixeloid))

@Composable
fun DatalithTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val dark = isSystemInDarkTheme()
    val p =
        remember(dark) {
            val variants =
                context.assets.open("datalith.json").bufferedReader().use {
                    JSONObject(it.readText()).getJSONArray("themes")
                }
            val mode = if (dark) "dark" else "light"
            val json =
                (0 until variants.length())
                    .map { variants.getJSONObject(it) }
                    .first { it.getString("mode") == mode }
                    .getJSONObject("colors")
            fun token(key: String) = Color(android.graphics.Color.parseColor(json.getString(key)))
            Palette(
                token("background"),
                token("foreground"),
                token("accent.background"),
                token("base.green"),
                token("base.yellow"),
                token(if (json.has("info")) "info" else "base.cyan"),
            )
        }
    val scheme =
        (if (dark) darkColorScheme() else lightColorScheme()).copy(
            primary = p.accent,
            background = p.bg,
            surface = p.bg,
            onSurface = p.fg,
            onBackground = p.fg,
        )
    CompositionLocalProvider(LocalPalette provides p) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}
