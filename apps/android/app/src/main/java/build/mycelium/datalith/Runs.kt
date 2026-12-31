package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.DpOffset
import build.mycelium.datalith.core.datalithLink
import build.mycelium.datalith.core.Footnote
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
fun Runs(reader: Reader, runs: List<Inline>, style: TextStyle, ink: Color, modifier: Modifier = Modifier, checked: Boolean? = null) {
    if (runs.none { it.image != null }) {
        RichText(reader, runs, style, ink, modifier, checked)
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
fun RichText(reader: Reader, runs: List<Inline>, style: TextStyle, ink: Color, modifier: Modifier = Modifier, checked: Boolean? = null) {
    val palette = colors
    val code = styles.code
    val text = remember(reader, runs, palette, code) {
        val links = TextLinkStyles(SpanStyle(color = palette.textLink, textDecoration = TextDecoration.Underline))
        buildAnnotatedString {
            runs.forEach { run ->
                withStyle(SpanStyle(
                    fontWeight = when {
                        run.strong -> FontWeight.Bold
                        palette.dark && run.footnote?.definition == true -> FontWeight.SemiBold
                        else -> null
                    },
                    fontStyle = if (run.emphasis) FontStyle.Italic else null,
                    fontFamily = if (run.code) code.fontFamily else null,
                    fontFeatureSettings = if (run.code) "liga off" else null,
                    background = if (run.code) palette.surfaceSunken else Color.Unspecified,
                )) { appendRun(reader, run, links, palette.textMuted) }
            }
        }
    }
    var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
    var menu by remember { mutableStateOf<Pair<Inline, DpOffset>?>(null) }
    val tap = Modifier.pointerInput(reader, runs) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val link = layout?.linkAt(runs, down.position)
            if (link != null) {
                if (held(down)) {
                    menu = link to DpOffset(down.position.x.toDp(), (down.position.y - size.height).toDp())
                    consumeRelease()
                }
                return@awaitEachGesture
            }
            val up = waitForUpOrCancellation() ?: return@awaitEachGesture
            val result = layout ?: return@awaitEachGesture
            if ((up.position - down.position).getDistance() <= viewConfiguration.touchSlop) {
                up.consume()
                val mark = result.nearestFootnote(runs, up.position, Tokens.fib13.toPx(), Tokens.fib3.toPx())
                if (mark != null) {
                    reader.followFootnote(mark)
                    return@awaitEachGesture
                }
                val offset = result.getOffsetForPosition(up.position)
                reader.edit(runs, offset.coerceAtMost(text.length - 1).coerceAtLeast(0))
            }
        }
    }
    Box(modifier) {
        Text(highlighted(text), tap.strike(checked, ink) { layout }.drawBehind {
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
        menu?.let { LinkMenu(reader, it.first, it.second) { menu = null } }
    }
}

internal suspend fun AwaitPointerEventScope.consumeRelease() {
    do {
        val event = awaitPointerEvent(PointerEventPass.Initial)
        event.changes.forEach { it.consume() }
    } while (event.changes.any { it.pressed })
}

private fun TextLayoutResult.linkAt(runs: List<Inline>, point: Offset): Inline? {
    val index = getOffsetForPosition(point)
    var start = 0
    for (run in runs) {
        val end = start + run.value.length
        if (run.link != null && index in start..end && end > start) {
            val rect = getBoundingBox(index.coerceAtMost(end - 1))
            if (point.x in rect.left - rect.width..rect.right && point.y in rect.top..rect.bottom) return run
        }
        start = end
    }
    return null
}

private fun TextLayoutResult.nearestFootnote(runs: List<Inline>, point: Offset, dx: Float, dy: Float): Footnote? {
    var start = 0
    var best: Footnote? = null
    var distance = Float.MAX_VALUE
    for (run in runs) {
        val end = start + run.value.length
        if (run.footnote != null) for (index in start until end) {
            val rect = getBoundingBox(index)
            val gap = kotlin.math.abs(point.x - rect.center.x)
            if (gap <= rect.width / 2 + dx && gap < distance && point.y in rect.top - dy..rect.bottom + dy) {
                best = run.footnote
                distance = gap
            }
        }
        start = end
    }
    return best
}

private suspend fun AwaitPointerEventScope.held(down: PointerInputChange): Boolean {
    return withTimeoutOrNull(400) {
        while (true) {
            val next = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
            if (next.isConsumed || !next.pressed || (next.position - down.position).getDistance() > viewConfiguration.touchSlop) break
        }
        false
    } ?: true
}

@Composable
private fun LinkMenu(reader: Reader, run: Inline, offset: DpOffset, close: () -> Unit) {
    val uri = LocalUriHandler.current
    val context = LocalContext.current
    val files = LocalFiles.current
    val target = run.link.orEmpty()
    val path = run.path
    val external = target.startsWith("https://") || target.startsWith("http://") || target.startsWith("mailto:")
    AppMenu(true, close, offset = offset) {
        MenuRow("Open", if (external) "share" else "link") {
            close()
            when {
                path != null -> reader.follow(path, target)
                external -> runCatching { uri.openUri(target) }.onFailure { files.notifyUser("Couldn’t open this link.") }
                else -> reader.missing(run)
            }
        }
        path?.let { reader.folder.files[it] }?.let { entry ->
            MenuRow("Open in a New Tab", "plus") { close(); files.openNew(entry) }
        }
        MenuRow("Copy Link", "link") {
            close()
            files.copy(context, path?.let { datalithLink(reader.folder.name, it) } ?: target.ifBlank { run.value })
        }
    }
}

private fun AnnotatedString.Builder.appendRun(reader: Reader, run: Inline, links: TextLinkStyles, muted: Color) {
    val link = run.link
    val path = run.path
    val mark = run.footnote
    when {
        mark != null -> {
            val label = if (mark.definition) "Back to reference ${mark.number}" else "Footnote ${mark.number}"
            val style = TextLinkStyles(links.style?.copy(textDecoration = TextDecoration.None))
            val start = length
            withLink(LinkAnnotation.Clickable(label, style) { reader.followFootnote(mark) }) { append(run.value) }
            addTtsAnnotation(VerbatimTtsAnnotation(label), start, length)
        }
        link == null -> append(run.value)
        run.destination is build.mycelium.datalith.core.Destination.Loading ->
            withLink(LinkAnnotation.Clickable(link, links) { reader.missing(run) }) { append(run.value) }
        link.startsWith("https://") || link.startsWith("http://") || link.startsWith("mailto:") ->
            withLink(LinkAnnotation.Url(link, links)) { append(run.value) }
        path != null -> withLink(LinkAnnotation.Clickable(path, links) { reader.follow(path, link) }) { append(run.value) }
        run.value.isNotEmpty() -> withAnnotation("missing", link) {
            val style = TextLinkStyles(SpanStyle(color = muted))
            withLink(LinkAnnotation.Clickable(link, style) { reader.missing(run) }) { append(run.value) }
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
                    CompositionLocalProvider(LocalGroup provides (index to column)) {
                        Runs(reader, cell, style, if (index == 0) colors.textMuted else colors.text,
                            Modifier.width(widths[column]).padding(end = Tokens.fib13))
                    }
                }
            }
        }
    }
}
