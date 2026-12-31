package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.geometry.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import kotlinx.coroutines.launch

class Reader(
    val folder: Folder, val page: Page, private val navigate: (Entry, Visit) -> Unit,
    private val readOnly: () -> Unit, val followFootnote: (Footnote) -> Unit,
) {
    fun edit(runs: List<Inline>, offset: Int) {
        var local = offset
        for (run in runs) {
            if (local < run.value.length) {
                if (run.link != null || run.footnote != null) return
                if (!folder.writable) readOnly()
                else if (run.start != null) folder.ui.editing.begin(page, run.start + local)
                return
            }
            local -= run.value.length
        }
    }

    fun editAt(offset: Int) {
        if (!folder.writable) return readOnly()
        folder.ui.editing.begin(page, offset)
    }

    fun missing(run: Inline) {
        if (run.destination is Destination.Loading) {
            folder.ui.notices.add(Notice("Links are still being indexed.", false))
            return
        }
        val name = android.net.Uri.decode(run.link.orEmpty().ifBlank { run.value })
        folder.ui.notices.add(Notice("“$name” doesn’t exist.", false))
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
    val files = LocalFiles.current
    val note = page.note
    val scope = rememberCoroutineScope()
    val reader = remember(page, scroll) {
        val links by lazy { FootnoteLinks(note?.paragraphs.orEmpty()) }
        Reader(folder, page, navigate, files::readOnly) { mark ->
            val from = ReadingPlace(scroll.firstVisibleItemIndex, scroll.firstVisibleItemScrollOffset)
            val inset = (scroll.layoutInfo.viewportSize.height * .35f).toInt()
            links.follow(mark, from, inset)?.let { target ->
                scope.launch { scroll.animateScrollToItem(target.item, target.offset) }
            }
        }
    }
    val tab = folder.ui.tabs.current
    val toolbar = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.barAndroid.roundToPx() }
    val returnInset = with(androidx.compose.ui.platform.LocalDensity.current) { 120.dp.roundToPx() }
    LaunchedEffect(page, tab.readingOffset) {
        val offset = tab.readingOffset ?: return@LaunchedEffect
        val index = note?.paragraphs?.paragraphAt(offset) ?: -1
        if (index <= 0) scroll.scrollToItem(0)
        else scroll.scrollToItem(index + 1, -returnInset)
        tab.readingOffset = null
    }
    LaunchedEffect(page, tab.anchor) {
        val (path, title) = tab.anchor ?: return@LaunchedEffect
        if (path == page.entry.path) {
            page.anchorIndex(title)?.let { scroll.scrollToItem(it, -toolbar) }
            tab.anchor = null
        }
    }
    Column(Modifier.fillMaxSize().listInsets().centeredWidth(Tokens.measure)) {
        FindField(LocalFind.current)
        BoxWithConstraints(Modifier.fillMaxSize()) {
        val bottom = pageBottom()
        LazyColumn(Modifier.fillMaxSize().endOfNote(reader, scroll), state = scroll,
            contentPadding = PaddingValues(top = Tokens.fib8, bottom = bottom),
        ) {
            item {
                CompositionLocalProvider(LocalItem provides 0) {
                    Column(Modifier.fillMaxWidth()) {
                        Box(Modifier.padding(start = Tokens.marginAndroid, end = Tokens.barAndroid)) { FileTitle(page.entry) }
                        note?.propertyError?.let { PropertyIssue(reader, it) }
                        if (!note?.properties.isNullOrEmpty()) Properties(reader, note.properties)
                    }
                }
            }
            if (page.entry.icon == "image" && page.image == null) item {
                Box(Modifier.padding(Tokens.marginAndroid)) { UnavailableImage(page.entry.path.substringAfterLast('/'), false) }
            }
            page.image?.let { bitmap ->
                item { PhotoThumbnail(bitmap, page.entry.title, Modifier.fillMaxWidth().height(maxHeight - 100.dp)) }
            }
            page.text?.let { source ->
                item { Text(source, Modifier.padding(horizontal = Tokens.marginAndroid), style = styles.body) }
            }
            itemsIndexed(note?.paragraphs.orEmpty()) { index, paragraph ->
                if (index == note?.firstFootnote) {
                    val divider = Modifier.padding(horizontal = Tokens.marginAndroid)
                    if (colors.dark) {
                        HorizontalDivider(divider.padding(top = Tokens.fib21, bottom = Tokens.fib5),
                            thickness = Tokens.fib2, color = colors.textMuted)
                    } else NoteDivider(divider.padding(top = Tokens.fib13))
                }
                CompositionLocalProvider(LocalItem provides index + 1) { ParagraphView(reader, paragraph) }
            }
        }
        }
    }
}

@Composable
private fun PropertyIssue(reader: Reader, message: String) {
    val files = LocalFiles.current
    val source = reader.page.source
    val issue = remember(source) { propertyIssue(source) }
    val label = issue?.let { "Line ${it.line} · ${it.message}" } ?: message
    Text(label, Modifier.fillMaxWidth().clickable {
        if (!reader.folder.writable) files.readOnly()
        else reader.folder.ui.editing.begin(reader.page, yamlLineEnd(source, (issue?.line?.toInt() ?: 1) - 1))
    }.padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8), color = colors.danger.readableOn(colors.surface))
}

@Composable
private fun Properties(reader: Reader, properties: List<Field>) {
    val nameWidth = if (largeInterfaceText) .45f else 1f / 3
    Column(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8)
        .background(colors.surfaceSunken).padding(horizontal = Tokens.fib13)) {
        properties.forEachIndexed { index, property ->
            if (index > 0) HorizontalDivider()
            Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.fib5),
                verticalAlignment = Alignment.CenterVertically) {
                CompositionLocalProvider(LocalGroup provides (index + 1 to 0)) {
                    Text(highlighted(androidx.compose.ui.text.AnnotatedString(property.name)), Modifier.weight(nameWidth), color = colors.textMuted)
                }
                val tags = property.name.equals("tags", true)
                FlowRow(Modifier.weight(1f - nameWidth), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5),
                    verticalArrangement = Arrangement.spacedBy(Tokens.fib3)) {
                    if (property.items.isEmpty()) Text("–")
                    property.items.forEachIndexed { i, part ->
                        val tag = if (tags) Modifier.background(colors.hairline)
                            .padding(horizontal = Tokens.fib8, vertical = Tokens.fib3) else Modifier
                        val comma = if (!tags && i != property.items.lastIndex) "," else ""
                        CompositionLocalProvider(LocalGroup provides (index + 1 to i + 1)) {
                            RichText(reader, listOf(part.copy(value = part.value + comma)), styles.ui, colors.text, tag)
                        }
                    }
                }
            }
        }
    }
}

private fun Modifier.endOfNote(reader: Reader, scroll: LazyListState): Modifier {
    if (reader.page.note == null) return this
    return unhandledTap(reader, scroll) { point ->
        val layout = scroll.layoutInfo
        val last = layout.visibleItemsInfo.lastOrNull() ?: return@unhandledTap
        if (last.index == layout.totalItemsCount - 1 && point.y >= last.offset + last.size - layout.viewportStartOffset) {
            reader.editAt(reader.page.source.length)
        }
    }
}

private fun Modifier.unhandledTap(reader: Reader, key: Any, tap: androidx.compose.ui.unit.Density.(Offset) -> Unit) = pointerInput(reader, key) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val up = waitForUpOrCancellation() ?: return@awaitEachGesture
        if (!up.isConsumed && (up.position - down.position).getDistance() <= viewConfiguration.touchSlop) {
            tap(up.position)
        }
    }
}

private fun Modifier.paragraphTaps(reader: Reader, p: Line, space: androidx.compose.ui.unit.Dp): Modifier {
    if (p.runs.isEmpty() || p.code) return this
    return unhandledTap(reader, p) { point ->
        val source = reader.page.source
        val offset = when {
            point.y >= space.toPx() -> source.take(p.end).trimEnd('\n', '\r').length
            p.start >= 2 && source[p.start - 2] == '\n' -> p.start - 1
            else -> p.start
        }
        reader.editAt(offset)
    }
}

@Composable
private fun NoteDivider(modifier: Modifier = Modifier) {
    HorizontalDivider(modifier, thickness = Tokens.borderWidth, color = colors.border)
}

@Composable
private fun ParagraphView(reader: Reader, p: Line) {
    val margin = Tokens.marginAndroid
    val space = when {
        p.heading > 0u -> Tokens.fib21
        p.task != null -> Tokens.fib13
        p.listDepth > 0u -> Tokens.fib8
        else -> Tokens.fib13
    }
    val indent = (p.listDepth.toInt() - 1).coerceIn(0, 6)
    val find = LocalFind.current
    val accent = if (find.flash != null && find.current?.item == LocalItem.current) Modifier.passageTint(find) else Modifier
    Row(Modifier.fillMaxWidth().paragraphTaps(reader, p, space).padding(start = margin + Tokens.fib21 * indent,
        end = if (p.table.isEmpty()) margin else 0.dp, top = space).then(accent).quote(p, space)) {
        val checked = p.task?.checked
        when {
            p.task != null -> {
                val files = LocalFiles.current
                TaskMark(p.task.checked, Modifier.padding(top = Tokens.fib2, end = Tokens.fib13)) {
                    files.toggle(reader.page, p.task)
                }
            }
            p.prefix.isNotEmpty() -> Text(p.prefix, Modifier.widthIn(min = Tokens.iconMd), style = styles.body)
        }
        val muted = checked == true || p.heading > 4u
        val ink = if (muted) colors.textMuted else colors.text
        when {
            p.rule -> NoteDivider()
            p.table.isNotEmpty() -> ReadingTable(reader, p.table)
            p.code -> CodeBlock(p.runs.joinToString("") { it.value }.trimEnd('\n'))
            else -> FormattedParagraph(reader, p, ink)
        }
    }
}

@Composable
private fun CodeBlock(code: String) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val files = LocalFiles.current
    Row(Modifier.fillMaxWidth().background(colors.codeSurface)) {
        Text(highlighted(androidx.compose.ui.text.AnnotatedString(code)),
            Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(Tokens.fib13),
            style = styles.code.copy(fontFeatureSettings = "liga off"))
        IconButton({ files.copy(context, code) }) { PixelIcon("copy", "Copy code", small = true) }
    }
}

@Composable
private fun FormattedParagraph(reader: Reader, p: Line, ink: Color) {
    val style = when (p.heading.toInt()) {
        0 -> styles.body
        1 -> styles.h1
        2 -> styles.h2
        else -> styles.h3
    }
    val marker = if (p.heading > 0u) Modifier.semantics { heading() } else Modifier
    Runs(reader, p.runs, style, ink, marker, p.task?.checked)
}

@Composable
private fun Modifier.quote(line: Line, space: androidx.compose.ui.unit.Dp): Modifier {
    if (line.quoteDepth == 0) return this
    val tint = colors.textFaint
    return drawBehind {
        repeat(line.quoteDepth) {
            val extra = if (it < line.continuedQuotes) space.toPx() else 0f
            drawRect(tint, Offset(it * Tokens.fib13.toPx(), -extra), Size(Tokens.focusWidth.toPx(), size.height + extra))
        }
    }.padding(start = Tokens.fib13 * line.quoteDepth)
}

@Composable
internal fun TaskMark(done: Boolean, modifier: Modifier,
    enabled: Boolean = true, toggle: (() -> Unit)? = null) {
    val progress by androidx.compose.animation.core.animateFloatAsState(
        if (done) 1f else 0f, MaterialTheme.motionScheme.fastEffectsSpec())
    val target = if (toggle == null) Modifier else {
        val click = if (LocalFiles.current.folder.writable) toggleAction(done, toggle) else toggle
        Modifier.toggleable(done, enabled = enabled, role = Role.Checkbox) { click() }
            .semantics { contentDescription = if (done) "Completed" else "Not completed" }
    }
    Box(target.then(modifier), contentAlignment = Alignment.Center) {
        Box(Modifier.size(Tokens.checkbox).background(if (done) colors.accent else Color.Transparent)
            .border(Tokens.checkboxBorder, colors.textMuted), Alignment.Center) {
            if (progress > 0f) Box(Modifier.drawWithContent {
                clipRect(right = size.width * progress) { this@drawWithContent.drawContent() }
            }) { PixelIcon("check", tint = colors.textOnAccent, small = true) }
        }
    }
}
