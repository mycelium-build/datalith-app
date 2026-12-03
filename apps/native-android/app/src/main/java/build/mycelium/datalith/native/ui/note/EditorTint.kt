package build.mycelium.datalith.native.ui.note

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.text.TextLayoutResult
import build.mycelium.datalith.core.EditorStyle
import build.mycelium.datalith.core.EditorStyleRole
import build.mycelium.datalith.native.parity.EditorLink
import build.mycelium.datalith.native.parity.editorRoleColor
import build.mycelium.datalith.native.theme.Palette
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext

// Syntax tinting of the note in editing (S3 fix). The core says what each run of the source is
// (EditorSession.styles, written once for both apps); the field keeps its TextFieldState and the
// core's undo stack, lays its text out once, and draws it transparent. The tint is painted here
// from that same layout, each style clipped to its runs, so no second layout runs per keystroke.

/** The style runs of [text], as the core computed them for it. */
class Tint(val text: String, val runs: List<EditorStyle>) {
    /**
     * The runs moved onto [now], the text the widget shows: as they are for the same text; else
     * across the one edit between their common start and end (runs after it shift, a run cut by
     * it stops at its start or resumes after it) until the core's runs for [now] arrive.
     */
    fun on(now: CharSequence): List<EditorStyle> {
        if (now.length == text.length && now.contentEquals(text)) return runs
        val shortest = minOf(text.length, now.length)
        var prefix = 0
        while (prefix < shortest && text[prefix] == now[prefix]) prefix++
        var suffix = 0
        while (
            suffix < shortest - prefix &&
                text[text.length - 1 - suffix] == now[now.length - 1 - suffix]
        ) suffix++
        val editEnd = text.length - suffix
        val delta = now.length - text.length
        fun moved(at: Int, start: Boolean): Int =
            when {
                at <= prefix -> at
                at >= editEnd -> at + delta
                start -> editEnd + delta
                else -> prefix
            }
        return runs.mapNotNull { run ->
            val start = moved(run.start.toInt(), true)
            val end = moved(run.end.toInt(), false).coerceAtMost(now.length)
            if (start < end) run.copy(start = start.toUInt(), end = end.toUInt()) else null
        }
    }

    companion object {
        /** Each tinted frame's text and the runs drawn on it: the instrumented tests' window. */
        @Volatile var onDrawn: ((String, List<EditorStyle>) -> Unit)? = null
    }
}

/**
 * The runs to draw on [link]'s text now. The core computes them off the UI thread for the latest
 * text, one at a time; the runs of an older text are moved onto the new one meanwhile.
 */
@Composable
internal fun rememberTint(link: EditorLink): State<List<EditorStyle>> {
    var tint by remember(link) { mutableStateOf<Tint?>(null) }
    LaunchedEffect(link) {
        snapshotFlow { link.state.text.toString() }
            .conflate()
            .collect { text ->
                tint = withContext(Dispatchers.Default) { Tint(text, link.session.styles(text)) }
            }
    }
    return remember(link) { derivedStateOf { tint?.on(link.state.text).orEmpty() } }
}

private data class Look(val role: EditorStyleRole, val bold: Boolean, val italic: Boolean)

/** The slant of italic runs: Android's own fake italic. */
private const val SLANT = -0.25f

/**
 * Paints [layout] tinted by [runs], between [top] and [bottom] (field coordinates; only the lines
 * there are drawn). Code runs get the reader's code background; every other run its role's colour,
 * emboldened with a stroke of [boldStroke] pixels or slanted; the rest the text colour.
 */
internal fun DrawScope.drawTinted(
    layout: TextLayoutResult,
    runs: List<EditorStyle>,
    palette: Palette,
    boldStroke: Float,
    top: Float,
    bottom: Float,
) {
    val length = layout.layoutInput.text.length
    val height = layout.size.height.toFloat()
    if (layout.lineCount == 0 || bottom <= 0f || top >= height) return
    val first = layout.getLineForVerticalPosition(top.coerceIn(0f, height))
    val last = layout.getLineForVerticalPosition(bottom.coerceIn(0f, height))
    val from = layout.getLineStart(first)
    val to = layout.getLineEnd(last)
    val styled = Path()
    val code = Path()
    val looks = LinkedHashMap<Look, Pair<Path, MutableSet<Int>>>()
    for (run in runs) {
        val start = maxOf(run.start.toInt(), from)
        val end = minOf(run.end.toInt(), to, length)
        if (start >= end) continue
        val path = layout.getPathForRange(start, end)
        if (run.code) code.addPath(path)
        if (run.role == EditorStyleRole.TEXT && !run.bold && !run.italic) continue
        styled.addPath(path)
        val (union, lines) =
            looks.getOrPut(Look(run.role, run.bold, run.italic)) { Path() to mutableSetOf() }
        union.addPath(path)
        if (run.italic)
            for (line in layout.getLineForOffset(start)..layout.getLineForOffset(end - 1)) lines += line
    }
    val paragraph = layout.multiParagraph
    drawIntoCanvas { canvas ->
        canvas.save()
        canvas.clipRect(0f, layout.getLineTop(first), size.width, layout.getLineBottom(last))
        if (!code.isEmpty)
            canvas.drawPath(code, Paint().apply { color = palette.fg.copy(alpha = .06f) })
        canvas.save()
        canvas.clipPath(styled, ClipOp.Difference)
        paragraph.paint(canvas, palette.fg)
        canvas.restore()
        for ((look, entry) in looks) {
            val (union, lines) = entry
            val color = editorRoleColor(look.role, palette)
            fun paint() {
                paragraph.paint(canvas, color)
                if (look.bold) paragraph.paint(canvas, color, drawStyle = Stroke(boldStroke))
            }
            canvas.save()
            canvas.clipPath(union)
            if (!look.italic) paint()
            else
                for (line in lines) {
                    // Slanted about the line's baseline, inside the line.
                    canvas.save()
                    canvas.clipRect(0f, layout.getLineTop(line), size.width, layout.getLineBottom(line))
                    val baseline = layout.getLineBaseline(line)
                    canvas.translate(0f, baseline)
                    canvas.nativeCanvas.skew(SLANT, 0f)
                    canvas.translate(0f, -baseline)
                    paint()
                    canvas.restore()
                }
            canvas.restore()
        }
        canvas.restore()
    }
    Tint.onDrawn?.invoke(layout.layoutInput.text.text, runs)
}
