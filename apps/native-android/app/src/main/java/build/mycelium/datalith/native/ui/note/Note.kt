package build.mycelium.datalith.native.ui.note

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.shell.TaskCheckbox
import build.mycelium.datalith.native.shell.taskLabelAlignment
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.ReadOnlyChip
import build.mycelium.datalith.native.ui.syntaxHighlight
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.launch
import uniffi.datalith_android_ffi.*

// TextLayoutResult uses UTF-16 offsets, as do the source ranges from the Markdown renderer.
@Composable
private fun ReadingText(
    text: AnnotatedString,
    modifier: Modifier = Modifier,
    style: TextStyle = LocalTextStyle.current,
    color: Color = colors.fg,
    maxLines: Int = Int.MAX_VALUE,
    overflow: TextOverflow = TextOverflow.Clip,
    edit: ((Int, Float) -> Unit)?,
    sourceOffset: (Int) -> Int,
    linkAt: (Int, Boolean) -> Unit = { _, _ -> },
    linkActions: List<CustomAccessibilityAction> = emptyList(),
) {
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var y by remember { mutableFloatStateOf(0f) }
    val editAt by rememberUpdatedState(edit)
    val offsetAt by rememberUpdatedState(sourceOffset)
    val link by rememberUpdatedState(linkAt)
    Text(
        text,
        modifier
            .onGloballyPositioned { y = it.positionInWindow().y }
            .semantics {
                customActions =
                    if (edit == null) linkActions
                    else
                        linkActions +
                            CustomAccessibilityAction("Edit here") {
                                edit(sourceOffset(0), y)
                                true
                            }
            }
            .pointerInput(text, edit != null) {
                fun TextLayoutResult.glyphAt(point: Offset): Int? {
                    // A caret boundary can belong to the next span even when the previous glyph was
                    // hit.
                    val offset = getOffsetForPosition(point)
                    return listOf(offset, offset - 1).firstOrNull {
                        it in text.indices && getBoundingBox(it).contains(point)
                    }
                }
                fun follow(point: Offset, held: Boolean) {
                    layout?.glyphAt(point)?.let { link(it, held) }
                }
                detectTapGestures(
                    onTap = { follow(it, false) },
                    onLongPress = { follow(it, true) },
                    onDoubleTap =
                        if (edit == null) null
                        else
                            { point ->
                                layout?.let { result ->
                                    val char =
                                        result.glyphAt(point) ?: result.getOffsetForPosition(point)
                                    editAt?.invoke(offsetAt(char), y + point.y)
                                }
                            },
                )
            },
        style = style,
        color = color,
        maxLines = maxLines,
        overflow = overflow,
        onTextLayout = { layout = it },
    )
}

@Composable
private fun PropertyRows(spans: List<Span>, raw: String, edit: ((Int, Float) -> Unit)?) {
    // Rendered YAML values can omit quotes, wiki syntax and list markers. Locate each
    // displayed line in source order so tapping a later list item keeps its own offset.
    val positions =
        remember(spans, raw) {
            var next = 0
            spans.map { span ->
                val starts = mutableListOf<Int>()
                for (line in span.text.split('\n')) {
                    val start = raw.indexOf(line, next).takeIf { it >= 0 } ?: next
                    starts += start
                    next = (start + line.length).coerceAtMost(raw.length)
                }
                starts
            }
        }
    val pairs = remember(spans) { spans.chunked(2) }
    val style =
        LocalTextStyle.current.copy(
            fontSize = 14.sp,
            lineBreak = LineBreak.Paragraph,
            hyphens = Hyphens.None,
        )
    val keyStyle = style.copy(fontWeight = FontWeight.Bold)
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val minimum =
        remember(pairs, measurer, keyStyle, density) {
            with(density) {
                pairs
                    .maxOfOrNull { pair ->
                        pair.first().text.split(Regex("\\s+")).maxOf { word ->
                            measurer.measure(word, keyStyle, softWrap = false).size.width
                        }
                    }
                    ?.toDp() ?: 0.dp
            }
        }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val keyWidth = (maxWidth - 8.dp) * .38f
        val stacked = keyWidth < minimum
        val keyLines = if (minimum > maxWidth) 1 else Int.MAX_VALUE
        Column(verticalArrangement = Arrangement.spacedBy(if (stacked) 6.dp else 0.dp)) {
            for ((row, pair) in pairs.withIndex()) {
                @Composable
                fun cell(column: Int, modifier: Modifier = Modifier) {
                    val text = pair[column].text
                    ReadingText(
                        AnnotatedString(text),
                        modifier,
                        if (column == 0) keyStyle else style,
                        if (column == 0) colors.fg else colors.muted,
                        if (column == 0 && stacked) keyLines else Int.MAX_VALUE,
                        if (column == 0 && stacked) TextOverflow.Ellipsis else TextOverflow.Clip,
                        edit = edit,
                        sourceOffset = { offset ->
                            val prefix = text.take(offset)
                            positions[row * 2 + column][prefix.count { it == '\n' }] + offset -
                                (prefix.lastIndexOf('\n') + 1)
                        },
                    )
                }
                if (stacked)
                    Column {
                        cell(0)
                        cell(1)
                    }
                else
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        cell(0, Modifier.width(keyWidth))
                        cell(1)
                    }
            }
        }
    }
}

@Composable
fun DocumentCaption(path: String, readOnly: Boolean, singleLine: Boolean = false) {
    Row(
        Modifier.fillMaxWidth().padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            path.replace("/", " › "),
            modifier = Modifier.weight(1f, fill = false),
            maxLines = if (singleLine) 1 else Int.MAX_VALUE,
            overflow = if (singleLine) TextOverflow.MiddleEllipsis else TextOverflow.Clip,
            fontSize = 13.sp,
            color = colors.muted,
        )
        if (readOnly) ReadOnlyChip()
    }
}

@Composable
fun Title(text: String, verticalPadding: Dp = 12.dp) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = verticalPadding),
        color = colors.fg,
        fontFamily = fonts.headings,
        fontSize = 20.sp,
        lineHeight = 28.sp,
        maxLines = 1,
        overflow = TextOverflow.MiddleEllipsis,
    )
}

@Composable
fun Note(s: WorkspaceState, vm: Workspace, scroll: ScrollState, tableBounds: (Int, Rect?) -> Unit) {
    val doc = s.document ?: return
    val editing = s.editor
    val scheme = colors
    val scope = rememberCoroutineScope()
    var tapWindowY by remember { mutableStateOf<Float?>(null) }
    var editorWindowY by remember { mutableFloatStateOf(0f) }
    var caretAligned by remember(editing != null) { mutableStateOf(false) }
    fun edit(offset: Int, y: Float) {
        if (s.readOnly) return
        tapWindowY = y
        vm.startEdit(offset)
    }
    val editText = if (s.readOnly) null else ::edit
    Column(
        Modifier.fillMaxSize().verticalScroll(scroll),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            Modifier.widthIn(
                    max =
                        if (
                            build.mycelium.datalith.native.shell.LocalWindowLayout.current.width ==
                                androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
                                    .Expanded
                        )
                            720.dp
                        else 680.dp
                )
                .fillMaxWidth()
        ) {
            val filename = doc.path.substringAfterLast('/')
            DocumentCaption(doc.path, s.readOnly)
            if (
                editing == null && doc.blocks.none { it.kind == BlockKind.HEADING && it.level == 1 }
            ) {
                Text(
                    filename.substringBeforeLast('.'),
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    color = scheme.fg,
                    fontFamily = fonts.headings,
                    fontSize = 24.sp,
                    lineHeight = 32.sp,
                )
            }
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (editing != null) {
                    val readingOffset = remember { scroll.value }
                    val focus = remember { FocusRequester() }
                    val ime = LocalSoftwareKeyboardController.current
                    val tint =
                        syntaxHighlight(
                            editing.text,
                            scheme,
                            doc.path,
                            { vm.render(editing.text) },
                        ) { original, liveBlocks ->
                            val result = AnnotatedString.Builder(original)
                            fun mark(style: SpanStyle, start: Int, end: Int) {
                                if (start in 0 until end && end <= original.length)
                                    result.addStyle(style, start, end)
                            }
                            for (block in liveBlocks) {
                                if (
                                    block.kind == BlockKind.PROPERTIES ||
                                        block.kind == BlockKind.INVALID_PROPERTIES
                                ) {
                                    var pos = 0
                                    for (line in
                                        original.text
                                            .take(block.range.end.coerceAtMost(original.length))
                                            .split('\n')) {
                                        val colon = line.indexOf(':')
                                        val end = pos + line.length
                                        if (line.trim() == "---")
                                            mark(SpanStyle(color = scheme.muted), pos, end)
                                        else if (colon >= 0)
                                            mark(
                                                SpanStyle(color = scheme.success),
                                                pos + colon + 1,
                                                end,
                                            )
                                        else mark(SpanStyle(color = scheme.success), pos, end)
                                        pos = end + 1
                                    }
                                    continue
                                }
                                mark(
                                    SpanStyle(color = scheme.muted),
                                    block.range.start,
                                    block.range.end,
                                )
                                for (span in block.spans) {
                                    val link = span.wikiTarget != null || span.url != null
                                    mark(
                                        SpanStyle(
                                            color = if (link) scheme.accent else scheme.fg,
                                            fontWeight =
                                                if (span.bold || block.kind == BlockKind.HEADING)
                                                    FontWeight.Bold
                                                else null,
                                            fontStyle = if (span.italic) FontStyle.Italic else null,
                                        ),
                                        span.range.start,
                                        span.range.end,
                                    )
                                }
                            }
                            result.toAnnotatedString()
                        }
                    var editorLayout by remember { mutableStateOf<TextLayoutResult?>(null) }
                    val liveEditor by rememberUpdatedState(editing)
                    BasicTextField(
                        value = editing,
                        onValueChange = vm::change,
                        modifier =
                            Modifier.fillMaxWidth()
                                .heightIn(min = 100.dp)
                                .focusRequester(focus)
                                .pointerInput(doc.path) {
                                    var lastUp = -viewConfiguration.doubleTapTimeoutMillis
                                    var lastPoint = Offset.Zero
                                    awaitEachGesture {
                                        val down = awaitFirstDown(false, PointerEventPass.Initial)
                                        val double =
                                            down.uptimeMillis - lastUp in
                                                viewConfiguration
                                                    .doubleTapMinTimeMillis..viewConfiguration
                                                        .doubleTapTimeoutMillis &&
                                                (down.position - lastPoint).getDistance() <=
                                                    viewConfiguration.touchSlop * 2
                                        if (double) down.consume()
                                        var moved = false
                                        do {
                                            val p =
                                                awaitPointerEvent(PointerEventPass.Initial)
                                                    .changes
                                                    .first()
                                            moved =
                                                moved ||
                                                    (p.position - down.position).getDistance() >
                                                        viewConfiguration.touchSlop
                                            if (double) p.consume()
                                        } while (p.pressed)
                                        if (double && !moved) {
                                            editorLayout?.let { layout ->
                                                val word =
                                                    layout.getWordBoundary(
                                                        layout.getOffsetForPosition(down.position)
                                                    )
                                                vm.change(liveEditor.copy(selection = word))
                                            }
                                        }
                                        lastUp =
                                            if (double || moved)
                                                -viewConfiguration.doubleTapTimeoutMillis
                                            else down.uptimeMillis
                                        lastPoint = down.position
                                    }
                                }
                                .onGloballyPositioned { editorWindowY = it.positionInWindow().y }
                                .semantics { contentDescription = "Markdown editor" },
                        textStyle =
                            TextStyle(
                                color = scheme.fg,
                                fontFamily = fonts.code,
                                fontSize = 15.sp,
                                lineHeight = 23.sp,
                            ),
                        cursorBrush = SolidColor(scheme.accent),
                        visualTransformation = tint,
                        onTextLayout = { layout ->
                            editorLayout = layout
                            val targetY = tapWindowY
                            if (!caretAligned && targetY != null) {
                                caretAligned = true
                                val caret = layout.getCursorRect(editing.selection.end)
                                scope.launch {
                                    withFrameNanos {}
                                    scroll.scrollTo(
                                        (scroll.value + editorWindowY + caret.top - targetY)
                                            .toInt()
                                            .coerceAtLeast(0)
                                    )
                                }
                            }
                        },
                    )
                    LaunchedEffect(s.focusEditorOnOpen) {
                        if (s.focusEditorOnOpen) {
                            focus.requestFocus()
                            ime?.show()
                            vm.editorFocused()
                        }
                    }
                    DisposableEffect(Unit) {
                        onDispose {
                            tapWindowY = null
                            scope.launch { scroll.scrollTo(readingOffset) }
                        }
                    }
                } else if (doc.blocks.isEmpty()) {
                    ReadingText(
                        AnnotatedString(
                            doc.source.ifBlank { if (s.readOnly) "" else "Double tap to write" }
                        ),
                        Modifier.fillMaxWidth().padding(vertical = 24.dp),
                        style =
                            LocalTextStyle.current.copy(
                                fontSize = 16.sp,
                                lineHeight = 24.sp,
                                fontFamily = fonts.reading,
                                textAlign =
                                    if (doc.source.isBlank()) TextAlign.Center else TextAlign.Start,
                            ),
                        color = if (doc.source.isBlank()) scheme.muted else scheme.fg,
                        edit = editText,
                        sourceOffset = { it.coerceAtMost(doc.source.length) },
                    )
                } else {
                    val uri = LocalUriHandler.current
                    fun open(target: String, wiki: Boolean) =
                        vm.openLink(target, wiki, uri::openUri)
                    @Composable
                    fun body(block: Block) =
                        BlockView(block, ::edit, ::open, vm::link, vm::toggle, s.readOnly)
                    val title =
                        doc.blocks.firstOrNull { it.kind == BlockKind.HEADING && it.level == 1 }
                    if (title != null) body(title)
                    for (block in doc.blocks) if (block !== title)
                        when (block.kind) {
                            BlockKind.PROPERTIES,
                            BlockKind.INVALID_PROPERTIES ->
                                Column(
                                    Modifier.fillMaxWidth()
                                        .background(
                                            scheme.fg.copy(alpha = .05f),
                                            RoundedCornerShape(8.dp),
                                        )
                                        .padding(10.dp)
                                ) {
                                    if (block.kind == BlockKind.INVALID_PROPERTIES) {
                                        Text(
                                            "Invalid properties",
                                            fontSize = 13.sp,
                                            color = scheme.muted,
                                        )
                                        ReadingText(
                                            AnnotatedString(block.spans.first().text),
                                            style =
                                                LocalTextStyle.current.copy(
                                                    fontFamily = fonts.code,
                                                    fontSize = 14.sp,
                                                ),
                                            edit = editText,
                                            sourceOffset = { block.range.start + it },
                                        )
                                    } else
                                        PropertyRows(
                                            block.spans,
                                            doc.source.substring(0, block.range.end),
                                            editText,
                                        )
                                }
                            BlockKind.TABLE -> {
                                DisposableEffect(block) {
                                    onDispose { tableBounds(block.range.start, null) }
                                }
                                BoxWithConstraints(
                                    Modifier.fillMaxWidth().onGloballyPositioned {
                                        tableBounds(block.range.start, it.boundsInRoot())
                                    }
                                ) {
                                    val cellWidth =
                                        maxOf(
                                            136.dp,
                                            maxWidth /
                                                (block.rows.maxOfOrNull { it.size } ?: 1)
                                                    .coerceAtLeast(1),
                                        )
                                    Column(Modifier.horizontalScroll(rememberScrollState())) {
                                        block.rows.forEachIndexed { rowIndex, row ->
                                            Row(Modifier.height(IntrinsicSize.Min)) {
                                                for ((column, start) in row.withIndex()) {
                                                    val end =
                                                        row.getOrNull(column + 1)
                                                            ?: block.nextRowStart(rowIndex)
                                                    val spans = block.spans.subList(start, end)

                                                    Box(
                                                        Modifier.width(cellWidth)
                                                            .fillMaxHeight()
                                                            .border(.5.dp, scheme.hairline)
                                                            .padding(6.dp)
                                                    ) {
                                                        body(
                                                            block.copy(
                                                                kind = BlockKind.PARAGRAPH,
                                                                spans =
                                                                    if (rowIndex == 0)
                                                                        spans.map {
                                                                            it.copy(bold = true)
                                                                        }
                                                                    else spans,
                                                            )
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            BlockKind.IMAGE -> EmbeddedImage(doc.path, block, s.vault?.uri, vm)
                            else -> body(block)
                        }
                }
                Spacer(Modifier.height(64.dp))
            }
        }
    }
}

private sealed interface ImagePreview {
    data object Loading : ImagePreview

    data object Missing : ImagePreview

    data object Unreadable : ImagePreview

    data class Ready(val path: String, val bitmap: android.graphics.Bitmap) : ImagePreview
}

@Composable
private fun EmbeddedImage(note: String, block: Block, vault: String?, vm: Workspace) {
    val target = block.imagePath.orEmpty()
    val label = block.spans.joinToString("") { it.text }.ifBlank { target }
    key(vault, note, target) {
        val preview by
            produceState<ImagePreview>(ImagePreview.Loading) {
                value =
                    try {
                        val path = vm.resolveImage(note, target)
                        if (path == null) ImagePreview.Missing
                        else
                            vm.image(path)?.let { ImagePreview.Ready(path, it) }
                                ?: ImagePreview.Unreadable
                    } catch (e: kotlinx.coroutines.CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        ImagePreview.Unreadable
                    }
            }
        when (val image = preview) {
            ImagePreview.Loading ->
                CircularProgressIndicator(Modifier.size(20.dp), color = colors.muted)
            ImagePreview.Missing,
            ImagePreview.Unreadable ->
                Text(
                    if (image == ImagePreview.Missing) "Image not found · $label"
                    else "Can’t display this image",
                    Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                    color = colors.muted,
                    fontSize = 14.sp,
                )
            is ImagePreview.Ready ->
                Image(
                    image.bitmap.asImageBitmap(),
                    label,
                    Modifier.widthIn(max = 680.dp).clickable(onClickLabel = "Open image") {
                        vm.openImage(image.path)
                    },
                )
        }
    }
}

private fun Block.nextRowStart(index: Int): Int {
    for (next in index + 1 until rows.size) rows[next].firstOrNull()?.let {
        return it
    }
    return spans.size
}

@Composable
internal fun ReadOnlyBlock(block: Block) {
    val uri = LocalUriHandler.current
    BlockView(
        block,
        { _, _ -> },
        { target, wiki ->
            if (!wiki && (target.startsWith("https://") || target.startsWith("http://")))
                uri.openUri(target)
        },
        { _, _ -> },
        {},
        true,
    )
}

@Composable
private fun BlockView(
    block: Block,
    edit: (Int, Float) -> Unit,
    open: (String, Boolean) -> Unit,
    linkSheet: (String, Boolean) -> Unit,
    toggle: (Block) -> Unit,
    readOnly: Boolean,
) {
    if (block.kind == BlockKind.RULE) {
        HorizontalDivider(color = colors.hairline)
        return
    }
    val scheme = colors
    val codeFont = fonts.code
    val annotated =
        remember(block, scheme, codeFont) {
            buildAnnotatedString {
                for (span in block.spans) {
                    val linked = span.wikiTarget != null || span.url != null
                    val color =
                        when {
                            span.wikiTarget != null && !span.resolved -> scheme.muted
                            linked || span.tag -> scheme.accent
                            else -> scheme.fg
                        }
                    withStyle(
                        SpanStyle(
                            color = color,
                            fontWeight = if (span.bold) FontWeight.Bold else null,
                            fontStyle = if (span.italic) FontStyle.Italic else null,
                            fontFamily = if (span.code) codeFont else null,
                            textDecoration =
                                when {
                                    span.strike -> TextDecoration.LineThrough
                                    linked -> TextDecoration.Underline
                                    else -> null
                                },
                        )
                    ) {
                        append(span.text)
                    }
                }
            }
        }
    Row(
        Modifier.fillMaxWidth()
            .padding(
                start = if (block.kind == BlockKind.LIST_ITEM) ((block.level - 1) * 16).dp else 0.dp
            ),
        verticalAlignment = Alignment.Top,
    ) {
        if (block.kind == BlockKind.LIST_ITEM) {
            if (block.checked != null)
                TaskCheckbox(
                    checked = block.checked == true,
                    enabled = !readOnly,
                    label = annotated.text,
                ) {
                    toggle(block)
                }
            else
                Text(
                    block.ordinal?.let { "$it. " } ?: "•  ",
                    color = scheme.muted,
                    fontSize = 16.sp,
                    lineHeight = 24.sp,
                )
        }
        if (block.kind == BlockKind.QUOTE) Text("│ ", color = scheme.muted, fontSize = 16.sp)
        val size =
            when (block.kind) {
                BlockKind.HEADING ->
                    when (block.level) {
                        1 -> 28
                        2 -> 22
                        else -> 18
                    }
                BlockKind.CODE -> 14
                else -> 16
            }
        fun spanAt(offset: Int): Pair<Span, Int>? {
            var column = offset
            for ((index, span) in block.spans.withIndex()) {
                if (column < span.text.length || index == block.spans.lastIndex)
                    return span to column
                column -= span.text.length
            }
            return null
        }
        ReadingText(
            annotated,
            Modifier.then(if (block.checked != null) taskLabelAlignment() else Modifier)
                .fillMaxWidth(),
            edit = if (readOnly) null else edit,
            sourceOffset = { offset ->
                spanAt(offset)?.let { (span, column) ->
                    (span.range.start + column).coerceAtMost(span.range.end)
                } ?: block.range.start
            },
            linkAt = { offset, held ->
                spanAt(offset)?.first?.let { span ->
                    val target = span.wikiTarget ?: span.url
                    if (target != null) {
                        if (held) linkSheet(target, span.wikiTarget != null)
                        else if (span.wikiTarget == null || span.resolved)
                            open(target, span.wikiTarget != null)
                    }
                }
            },
            linkActions =
                block.spans.mapNotNull { span ->
                    val target = span.wikiTarget?.takeIf { span.resolved } ?: span.url
                    target?.let {
                        CustomAccessibilityAction("Open " + span.text) {
                            open(it, span.wikiTarget != null)
                            true
                        }
                    }
                },
            style =
                LocalTextStyle.current.copy(
                    fontFamily =
                        when (block.kind) {
                            BlockKind.HEADING -> fonts.headings
                            BlockKind.CODE -> fonts.code
                            else -> fonts.reading
                        },
                    fontSize = size.sp,
                    lineHeight = (size * 1.5).sp,
                    fontWeight =
                        if (block.kind == BlockKind.HEADING) FontWeight.SemiBold
                        else FontWeight.Normal,
                ),
        )
    }
}
