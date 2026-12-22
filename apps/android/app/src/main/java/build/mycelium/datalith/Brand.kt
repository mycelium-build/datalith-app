package build.mycelium.datalith

import android.content.Context
import androidx.core.content.edit
import androidx.compose.foundation.Canvas
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.size
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalDensity
import kotlin.math.ceil
import kotlin.math.round
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.TextKey
import build.mycelium.datalith.core.text

enum class Face(val label: String, val path: String = label.replace(" ", "")) {
    PLEX("IBM Plex Sans"), MONO("JetBrains Mono"), LITERATA("Literata"), IBM("IBM Plex Serif"),
    NEWS("Newsreader"), SOURCE("Source Serif 4"), SPECTRAL("Spectral"), PIXEL("Pixeloid Sans", "Pixeloid");

    fun font(context: Context): FontFamily {
        val file = when (this) {
            NEWS -> "Newsreader16pt"
            PIXEL -> "PixeloidSans"
            else -> path
        }
        val stem = "fonts/$path/$file"
        return FontFamily(
            Font(stem + if (this == PIXEL) ".ttf" else "-Regular.ttf", context.assets),
            Font("$stem-Bold.ttf", context.assets, FontWeight.Bold),
        )
    }
}

class Fonts(context: Context) {
    private val preferences = context.getSharedPreferences("fonts", Context.MODE_PRIVATE)
    val families = Face.entries.associateWith { it.font(context) }
    val serifs = listOf(Face.LITERATA, Face.IBM, Face.NEWS, Face.SOURCE, Face.SPECTRAL)
    private val roles = mutableStateMapOf<TextKey, Face>()
    var serif by mutableStateOf(preferences.getBoolean("serif", false))
        private set

    fun titles(enabled: Boolean) {
        serif = enabled
        preferences.edit { putBoolean("serif", enabled) }
    }

    fun set(key: TextKey, face: Face) {
        roles[key] = face
        preferences.edit { putString(key.name, face.name) }
    }

    fun face(key: TextKey): Face = roles[key] ?: Face.valueOf(preferences.getString(key.name, null)
        ?: when (key) {
            TextKey.CODE -> Face.MONO
            TextKey.SERIF -> Face.LITERATA
            else -> Face.PLEX
        }.name)

    fun family(key: TextKey) = families.getValue(face(key))

    fun body(points: Int = 17, role: TextKey = TextKey.INTERFACE, bold: Boolean = false) =
        TextStyle(fontFamily = family(role), fontSize = points.sp, lineHeight = (points * 1.4).sp,
            fontWeight = if (bold) FontWeight.Bold else FontWeight.Normal)

    @Composable
    fun title(level: Int = 0, brand: Boolean = false): TextStyle {
        val useSerif = serif && !brand
        val points = when (level) {
            0 -> if (useSerif) 34 else 36
            1 -> if (useSerif) 26 else 27
            else -> if (useSerif) 17 else 18
        }
        val density = LocalDensity.current
        val bodySize = with(density) { body().fontSize.toDp().value }
        val scaled = headingSize(points, bodySize, useSerif)
        return TextStyle(fontSize = with(density) { scaled.dp.toSp() },
            lineHeight = with(density) { (scaled * 1.25f).dp.toSp() }, fontWeight = FontWeight.Bold,
            fontFamily = if (useSerif) family(TextKey.SERIF) else families.getValue(Face.PIXEL))
    }
}

val LocalFonts = staticCompositionLocalOf<Fonts> { error(text(TextKey.FONTS)) }

@Composable
fun Pixel(name: String, side: Dp = Tokens.iconMd, tint: Color = LocalContentColor.current) {
    val assets = LocalContext.current.assets
    val grid = remember(name) { assets.open("icons/$name.txt").bufferedReader().use { it.readLines() } }
    Canvas(Modifier.size(side)) {
        val unit = size.width / 7
        grid.forEachIndexed { y, row ->
            row.forEachIndexed { x, cell ->
                if (cell != ' ') drawRect(tint, Offset(x * unit, y * unit), Size(unit, unit),
                    alpha = if (cell == 's') 0.25f else 1f)
            }
        }
    }
}

internal fun headingSize(base: Int, body: Float, serif: Boolean): Float {
    val gain = (body - 17f).coerceAtLeast(0f)
    if (serif) return maxOf(base + gain, body)
    return maxOf(base + minOf(27f, round(gain / 9f) * 9f), ceil(body / 9f) * 9f)
}
