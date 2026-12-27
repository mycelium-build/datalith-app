package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp

@Composable
fun Runs(reader: Reader, runs: List<Inline>, style: TextStyle, ink: Color, modifier: Modifier = Modifier) {
    if (runs.none { it.image != null }) {
        RichText(reader, runs, style, ink, modifier)
        return
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(Tokens.fib5)) {
        var start = 0
        runs.forEachIndexed { index, run ->
            if (run.image != null) {
                if (index > start) RichText(reader, runs.subList(start, index), style, ink)
                EmbeddedImage(reader, run)
                start = index + 1
            }
        }
        if (start < runs.size) RichText(reader, runs.subList(start, runs.size), style, ink)
    }
}

@Composable
fun RichText(reader: Reader, runs: List<Inline>, style: TextStyle, ink: Color, modifier: Modifier = Modifier) {
    val palette = colors
    val code = styles.code
    val link = if (!palette.dark && palette.textLink == Color(0xff1871cc)) Color(0xff1666b8) else palette.textLink
    val text = remember(reader, runs, palette, code) {
        val links = TextLinkStyles(SpanStyle(color = link, textDecoration = TextDecoration.Underline))
        buildAnnotatedString {
            runs.forEach { run ->
                withStyle(SpanStyle(
                    fontWeight = if (run.strong) FontWeight.Bold else null,
                    fontStyle = if (run.emphasis) FontStyle.Italic else null,
                    fontFamily = if (run.code) code.fontFamily else null,
                    fontFeatureSettings = if (run.code) "liga off" else null,
                    background = if (run.code) palette.surfaceSunken else Color.Unspecified,
                )) { appendRun(reader, run, links, palette.textMuted) }
            }
        }
    }
    var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
    val tap = if (!reader.folder.writable) Modifier else Modifier.pointerInput(runs) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            val up = waitForUpOrCancellation() ?: return@awaitEachGesture
            val result = layout ?: return@awaitEachGesture
            if ((up.position - down.position).getDistance() <= viewConfiguration.touchSlop) {
                val offset = result.getOffsetForPosition(up.position)
                reader.edit(runs, offset.coerceAtMost(text.length - 1).coerceAtLeast(0))
            }
        }
    }
    Text(highlighted(text), modifier.then(tap).drawBehind {
        layout?.let { result ->
            text.getStringAnnotations("missing", 0, text.length).forEach { range ->
                val first = result.getLineForOffset(range.start)
                val last = result.getLineForOffset(range.end - 1)
                for (line in first..last) {
                    val left = result.getBoundingBox(maxOf(range.start, result.getLineStart(line))).left
                    val right = result.getBoundingBox(minOf(range.end, result.getLineEnd(line)) - 1).right
                    val y = result.getLineBaseline(line) + 3.dp.toPx()
                    drawLine(palette.textMuted, Offset(left, y), Offset(right, y), 1.5.dp.toPx(),
                        pathEffect = PathEffect.dashPathEffect(floatArrayOf(2.dp.toPx(), 2.dp.toPx())))
                }
            }
        }
    }, color = ink, style = style, onTextLayout = { layout = it })
}

private fun AnnotatedString.Builder.appendRun(reader: Reader, run: Inline, links: TextLinkStyles, muted: Color) {
    val link = run.link
    val path = run.path
    when {
        link == null -> append(run.value)
        link.startsWith("https://") || link.startsWith("http://") || link.startsWith("mailto:") ->
            withLink(LinkAnnotation.Url(link, links)) { append(run.value) }
        path != null -> withLink(LinkAnnotation.Clickable(path, links) { reader.follow(path, link) }) { append(run.value) }
        run.value.isNotEmpty() -> withAnnotation("missing", link) {
            withStyle(SpanStyle(color = muted)) { append(run.value) }
        }
    }
}

@Composable
fun ReadingTable(reader: Reader, rows: List<List<List<Inline>>>) {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val body = styles.body
    val widths = remember(rows, density, body) {
        List(rows.maxOf { it.size }) { column ->
            val px = rows.maxOf { row ->
                val text = row.getOrNull(column).orEmpty().joinToString("") { it.value }
                measurer.measure(text, body, softWrap = false).size.width
            }
            with(density) { px.toDp().coerceIn(72.dp, 240.dp) + Tokens.fib21 }
        }
    }
    val right = remember(rows) {
        val numeric = Regex("""[+-]?[0-9][0-9 .,/:–%+-]*""")
        widths.indices.map { i ->
            val values = rows.drop(1).map { r -> r.getOrNull(i).orEmpty().joinToString("") { it.value }.trim() }
                .filter(String::isNotEmpty)
            values.isNotEmpty() && values.all { numeric.matches(it) }
        }
    }
    Column(Modifier.horizontalScroll(rememberScrollState()).width(IntrinsicSize.Max)) {
        rows.forEachIndexed { index, row ->
            if (index > 0) HorizontalDivider()
            Row(Modifier.padding(vertical = Tokens.fib8)) {
                row.forEachIndexed { column, cell ->
                    val style = if (right[column]) styles.body.copy(textAlign = androidx.compose.ui.text.style.TextAlign.End)
                        else styles.body
                    Runs(reader, cell, style, if (index == 0) colors.textMuted else colors.text,
                        Modifier.width(widths[column]).padding(end = Tokens.fib13))
                }
            }
        }
    }
}
