package build.mycelium.datalith

import android.content.Context
import androidx.core.content.edit
import androidx.compose.foundation.Canvas
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.Dp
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
    var serifTitle by mutableStateOf(preferences.getBoolean("serif", false))
        private set

    var serifHeadings by mutableStateOf(preferences.getBoolean("serifHeadings", true))
        private set

    fun titles(enabled: Boolean) {
        serifTitle = enabled
        preferences.edit { putBoolean("serif", enabled) }
    }

    fun headings(enabled: Boolean) {
        serifHeadings = enabled
        preferences.edit { putBoolean("serifHeadings", enabled) }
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
    fun title(level: Int = 0, serif: Boolean = false): TextStyle {
        val points = when (level) {
            0 -> if (serif) 34 else 36
            1 -> if (serif) 26 else 27
            else -> if (serif) 17 else 18
        }
        return with(LocalDensity.current) {
            val size = headingSize(points, body().fontSize.toDp().value, serif, density)
            val leading = if (serif) size * 1.25f else size / 9 * 12
            TextStyle(fontSize = size.toSp(), lineHeight = leading.toSp(), fontWeight = FontWeight.Bold,
                fontFamily = if (serif) family(TextKey.SERIF) else families.getValue(Face.PIXEL))
        }
    }
}

@Composable
fun Title(value: String, modifier: Modifier = Modifier, level: Int = 0, serif: Boolean = false) {
    val style = LocalFonts.current.title(level, serif)
    val measure = rememberTextMeasurer()
    val screen = LocalDensity.current
    BoxWithConstraints(modifier) {
        val width = constraints.maxWidth
        val (lines, fitted) = remember(value, width, style, screen, measure, serif) {
            with(screen) {
                val minimum = if (serif) 18 * density else ceil(18 * density / 9) * 9
                var size = style.fontSize.toPx()
                var candidate = style
                fun fits(part: String) = measure.measure(part, candidate, softWrap = false).size.width <= width
                val parts = value.split(Regex("(?<=[ ._–—-])"))
                while (size > minimum && parts.any { !fits(it.trimEnd()) }) {
                    size = maxOf(minimum, size - if (serif) density else 9f)
                    candidate = style.copy(fontSize = size.toSp())
                }
                val wrapped = wrapTitle(parts, ::fits)
                val leading = when {
                    serif -> size * 1.25f
                    '\n' in wrapped -> size / 9 * 13
                    else -> size / 9 * 11
                }
                wrapped to candidate.copy(lineHeight = leading.toSp())
            }
        }
        // An unbroken name wider than the screen at the minimum size stays readable by scrolling.
        Text(lines, Modifier.horizontalScroll(rememberScrollState()), style = fitted, softWrap = false)
    }
}

internal fun wrapTitle(parts: List<String>, fits: (String) -> Boolean): String = buildString {
    var line = ""
    for (part in parts) {
        if (line.isNotEmpty() && !fits((line + part).trimEnd())) {
            appendLine(line.trimEnd())
            line = ""
        }
        line += part
    }
    append(line.trimEnd())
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

internal fun headingSize(base: Int, body: Float, serif: Boolean, density: Float = 1f): Float {
    val gain = (body - 17f).coerceAtLeast(0f)
    if (serif) return maxOf(base + gain, body) * density
    val scaled = (base + gain.coerceAtMost(27f)) * density
    val minimum = maxOf(18f, body) * density
    return maxOf(round(scaled / 9), ceil(minimum / 9)) * 9
}
