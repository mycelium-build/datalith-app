package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import build.mycelium.datalith.core.Run

class Reader(val folder: Folder, val page: Page, private val navigate: (Entry, Visit) -> Unit) {
    private val offsets = java.util.IdentityHashMap<Run, Int>()

    init {
        val blocks = page.positions?.blocks.orEmpty().filter {
            it.content !is BlockContent.Items && it.content !is BlockContent.Item && it.content !is BlockContent.Quote
        }
        page.note?.paragraphs.orEmpty().zip(blocks).forEach { (paragraph, block) ->
            when (val body = block.content) {
                is BlockContent.Heading -> locate(paragraph.runs, body.spans)
                is BlockContent.Paragraph -> locate(paragraph.runs, body.spans)
                is BlockContent.Table -> paragraph.table.flatten().zip(body.headers + body.rows.flatten())
                    .forEach { (runs, spans) -> locate(runs, spans) }
                else -> Unit
            }
        }
    }

    private fun locate(runs: List<Run>, spans: List<NoteSpan>) {
        runs.zip(spans).forEach { (run, span) ->
            val start = span.sourceStart.toInt()
            val exact = page.source.indexOf(run.value, start)
            offsets[run] = if (exact in start until span.sourceEnd.toInt()) exact else start
        }
    }

    fun edit(runs: List<Run>, offset: Int) {
        var local = offset
        for (run in runs) {
            if (local < run.value.length) {
                if (run.link == null) folder.ui.editing.begin(page, (offsets[run] ?: page.source.indexOf(run.value).coerceAtLeast(0)) + local)
                return
            }
            local -= run.value.length
        }
    }

    fun follow(path: String, link: String = "") {
        val file = folder.files[path] ?: return
        val tab = folder.ui.tabs.current
        val heading = android.net.Uri.decode(link.substringAfter('#', ""))
        if (heading.isNotBlank()) tab.anchor = path to heading
        navigate(file, Visit.Open)
    }
}

@Composable
fun NoteScreen(folder: Folder, page: Page, scroll: LazyListState, navigate: (Entry, Visit) -> Unit) {
    val reader = remember(page) { Reader(folder, page, navigate) }
    val note = page.note
    val tab = folder.ui.tabs.current
    val toolbar = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.barAndroid.roundToPx() }
    LaunchedEffect(page, tab.anchor) {
        val (path, title) = tab.anchor ?: return@LaunchedEffect
        if (path == page.entry.path) {
            val target = page.headings().drop(1).firstOrNull {
                it.title.equals(title, true) || it.title.replace(' ', '-').equals(title, true)
            }
            if (target != null) scroll.scrollToItem(target.index, -toolbar)
            tab.anchor = null
        }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        FindField(LocalFind.current)
        BoxWithConstraints(Modifier.fillMaxSize()) {
        val hasHeadings = note?.paragraphs?.any { it.heading > 0u } == true
        val bottom = if (hasHeadings) maxHeight - Tokens.barAndroid else Tokens.barAndroid + Tokens.fib34
        LazyColumn(Modifier.fillMaxSize(), state = scroll,
            contentPadding = PaddingValues(top = Tokens.fib8, bottom = bottom),
        ) {
            item {
                Column(Modifier.fillMaxWidth().padding(bottom = Tokens.fib8)) {
                    Box(Modifier.padding(start = Tokens.marginAndroid, end = Tokens.barAndroid)) { FileTitle(page.entry) }
                    if (!note?.properties.isNullOrEmpty()) Properties(reader, note.properties)
                }
            }
            page.image?.let { bitmap ->
                item { ZoomImage(bitmap, page.entry.title, Modifier.fillMaxWidth().height(maxHeight - 100.dp)) }
            }
            page.text?.let { source ->
                item { Text(source, Modifier.padding(horizontal = Tokens.marginAndroid), style = Styles.body) }
            }
            itemsIndexed(note?.paragraphs.orEmpty()) { index, paragraph ->
                CompositionLocalProvider(LocalItem provides index + 1) { ParagraphView(reader, paragraph) }
            }
        }
        }
    }
}

@Composable
private fun Properties(reader: Reader, properties: List<Property>) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8)
        .background(colors.surfaceSunken).padding(horizontal = Tokens.fib13)) {
        properties.forEachIndexed { index, property ->
            if (index > 0) HorizontalDivider(color = colors.hairline)
            Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.fib5),
                verticalAlignment = Alignment.CenterVertically) {
                Text(property.name, Modifier.weight(1f), color = colors.textMuted)
                val tags = property.name.equals("tags", true)
                FlowRow(Modifier.weight(2f), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5),
                    verticalArrangement = Arrangement.spacedBy(Tokens.fib3)) {
                    if (property.items.isEmpty()) Text(property.value)
                    property.items.forEachIndexed { i, part ->
                        val tag = if (tags) Modifier.background(colors.hairline)
                            .padding(horizontal = Tokens.fib8, vertical = Tokens.fib3) else Modifier
                        val comma = if (!tags && i != property.items.lastIndex) "," else ""
                        RichText(reader, listOf(part.copy(value = part.value + comma)), Styles.ui, colors.text, tag)
                    }
                }
            }
        }
    }
}

@Composable
private fun ParagraphView(reader: Reader, p: Paragraph) {
    val margin = Tokens.marginAndroid
    val space = when {
        p.heading > 0u -> Tokens.fib21
        p.task != null -> Tokens.fib13
        p.listDepth > 0u -> Tokens.fib8
        else -> Tokens.fib13
    }
    val indent = (p.listDepth.toInt() - 1).coerceIn(0, 6)
    Row(Modifier.fillMaxWidth().padding(start = margin + Tokens.fib21 * indent,
        end = if (p.table.isEmpty()) margin else 0.dp, top = space).quote(p.quoteDepth.toInt())) {
        val checked = p.task
        when {
            checked != null -> TaskMark(checked)
            p.prefix.isNotEmpty() -> Text(p.prefix, Modifier.widthIn(min = Tokens.iconMd), style = Styles.body)
        }
        val muted = checked == true || p.heading > 4u
        val ink = if (muted) colors.textMuted else colors.text
        when {
            p.rule -> HorizontalDivider()
            p.table.isNotEmpty() -> ReadingTable(reader, p.table)
            p.code -> Text(highlighted(androidx.compose.ui.text.AnnotatedString(p.runs.joinToString("") { it.value }.trimEnd('\n'))),
                Modifier.fillMaxWidth().background(colors.codeSurface).horizontalScroll(rememberScrollState())
                    .padding(Tokens.fib13), style = Styles.code.copy(fontFeatureSettings = "liga off"))
            else -> FormattedParagraph(reader, p, ink)
        }
    }
}

@Composable
private fun FormattedParagraph(reader: Reader, p: Paragraph, ink: Color) {
    val style = when (p.heading.toInt()) {
        0 -> Styles.body
        1 -> Styles.h1
        2 -> Styles.h2
        else -> Styles.h3
    }
    val format = if (p.task == true) style.copy(textDecoration = TextDecoration.LineThrough) else style
    val marker = if (p.heading > 0u) Modifier.semantics { heading() } else Modifier
    Runs(reader, p.runs, format, ink, marker)
}

@Composable
private fun Modifier.quote(depth: Int): Modifier {
    if (depth == 0) return this
    val tint = colors.textFaint
    return drawBehind {
        repeat(depth) { drawRect(tint, Offset(it * Tokens.fib13.toPx(), 0f), Size(2.dp.toPx(), size.height)) }
    }.padding(start = Tokens.fib13 * depth)
}

@Composable
private fun TaskMark(done: Boolean) {
    val fill = if (done) colors.accent else Color.Transparent
    Box(Modifier.padding(top = Tokens.fib2, end = Tokens.fib13).size(Tokens.checkbox)
        .background(fill).border(Tokens.checkboxBorder, colors.textMuted)
        .semantics { contentDescription = if (done) "Completed" else "Not completed" }, Alignment.Center) {
        if (done) PixelIcon("check", tint = colors.textOnAccent, small = true)
    }
}
