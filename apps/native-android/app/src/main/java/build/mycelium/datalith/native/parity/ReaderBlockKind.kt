package build.mycelium.datalith.native.parity

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.ui.text.Placeholder
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.ReaderBlock
import build.mycelium.datalith.core.ReaderBlockKind
import build.mycelium.datalith.core.ReaderSpan
import build.mycelium.datalith.core.ReaderView
import build.mycelium.datalith.core.SpanRole
import build.mycelium.datalith.native.shell.taskLabelAlignment
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.headingSize
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// The registry of ReaderBlockKind (architecture §12.7): how each kind of block of a note in
// reading is drawn, and what a tap on it reports. A new kind fails this build until it is drawn.
//
// Taps (spec §5.13): one tap reports where it landed and the core follows a link, shows an image
// or does nothing; two taps report it with a count of 2 and the core edits there. A long press on a
// link is reported (ReaderLongPressed: the core opens the link sheet); anywhere else it is the
// selection container's: it selects the text and offers Copy.

/** What a block needs from the reader around it. */
internal class ReaderContext(
    val reader: ReaderView,
    val dispatch: (Action) -> Unit,
    val loadImage: suspend (String) -> Bitmap?,
    val tableBounds: (Int, Rect?) -> Unit,
    val anchor: TapAnchor,
) {
    /** Two taps mean something: the vault is writable. */
    val editable
        get() = reader.tasksEnabled

    /** TalkBack's name for editing at a block ("Edit here"), when the note can be edited. */
    val editLabel: String?
        get() = reader.editAction
}

/**
 * One and two taps where they land, in this node's coordinates. One tap is reported at once when
 * two taps mean nothing ([double] false), else once the double-tap time has passed. A drag (the
 * selection's, the scroll's) is never a tap. A press where [held] answers true (a link) is this
 * modifier's: its events are consumed, so the selection does not start, and a long press there is
 * reported to [held] with `fire`. Any other long press is the selection's, and nothing is consumed.
 * The selection's own long press still fires on a still finger (no event is left to consume), so
 * [linkPressed] is told when a finger lands on a link and when it leaves it (or its press is
 * cancelled, as when the link sheet's window opens over it), for the text to stop being selectable
 * meanwhile (S2 re-review).
 */
internal fun Modifier.readerTaps(
    double: Boolean,
    held: ((Offset, fire: Boolean) -> Boolean)? = null,
    linkPressed: (Boolean) -> Unit = {},
    tapped: (Offset, Int) -> Unit,
): Modifier =
    pointerInput(double, held) {
        coroutineScope {
            var pending: Job? = null
            var lastUp = 0L
            var lastAt = Offset.Zero
            awaitEachGesture {
                // Seen in the Initial pass: the selection container under this modifier takes the
                // Main pass's events of a tap for itself.
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                val mine = held?.invoke(down.position, false) == true
                if (mine) {
                    down.consume()
                    linkPressed(true)
                }
                try {
                    var moved = false
                    val up =
                        withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                            var lifted: PointerInputChange? = null
                            while (lifted == null) {
                                val changes = awaitPointerEvent(PointerEventPass.Initial).changes
                                val change = changes.singleOrNull { it.id == down.id } ?: break
                                if (mine) change.consume()
                                val travel = (change.position - down.position).getDistance()
                                if (travel > viewConfiguration.touchSlop) {
                                    moved = true
                                    break
                                }
                                if (!change.pressed) lifted = change
                            }
                            lifted
                        }
                    if (up == null) {
                        if (mine && !moved) {
                            // A long press on a link: the core's sheet. The rest of the press is ours.
                            held?.invoke(down.position, true)
                            do {
                                val changes = awaitPointerEvent(PointerEventPass.Initial).changes
                                changes.forEach { it.consume() }
                            } while (changes.any { it.pressed })
                        }
                        return@awaitEachGesture
                    }
                    val at = up.position
                    val second =
                        pending?.isActive == true &&
                            down.uptimeMillis - lastUp <= viewConfiguration.doubleTapTimeoutMillis &&
                            (at - lastAt).getDistance() <= viewConfiguration.touchSlop * 4
                    pending?.cancel()
                    pending = null
                    if (second) tapped(at, 2)
                    else if (!double) tapped(at, 1)
                    else {
                        lastUp = up.uptimeMillis
                        lastAt = at
                        pending = launch {
                            delay(viewConfiguration.doubleTapTimeoutMillis)
                            tapped(at, 1)
                        }
                    }
                } finally {
                    if (mine) linkPressed(false)
                }
            }
        }
    }

/**
 * Text made of [spans] (each with its index in [block]), styled by role. A tap reports the span
 * under the finger and the source offset there; TalkBack offers the links and editing as actions.
 */
@Composable
private fun ReaderText(
    block: ReaderBlock,
    spans: List<IndexedValue<ReaderSpan>>,
    context: ReaderContext,
    style: TextStyle,
    modifier: Modifier = Modifier,
    images: Map<Int, InlineImage> = emptyMap(),
) {
    val palette = colors
    val code = fonts.code
    /** What [span] puts in the text: an inline image its alternative text, or a mark. */
    fun shown(span: IndexedValue<ReaderSpan>) =
        if (span.index in images) span.value.text.ifEmpty { "\uFFFD" } else span.value.text
    val text: AnnotatedString =
        remember(spans, palette, code, images.keys) {
            buildAnnotatedString {
                for (span in spans) {
                    if (span.index in images) appendInlineContent(inlineKey(span.index), shown(span))
                    else withStyle(spanStyle(span.value, palette, code)) { append(span.value.text) }
                }
            }
        }
    // Where each span starts in the text.
    val starts =
        remember(spans, images.keys) { spans.runningFold(0) { at, span -> at + shown(span).length } }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var top by remember { mutableFloatStateOf(0f) }
    /** The span under [point] (only on a glyph, unless [near]) and the source offset there. */
    fun hit(point: Offset, near: Boolean): Pair<IndexedValue<ReaderSpan>?, UInt>? {
        val result = layout ?: return null
        val offset = result.getOffsetForPosition(point)
        // The glyph under the finger: a caret boundary can belong to the next span.
        val glyph =
            listOf(offset, offset - 1).firstOrNull {
                it in text.indices && result.getBoundingBox(it).contains(point)
            }
        val at = glyph ?: offset.coerceAtMost(text.length)
        val position =
            (spans.indices.lastOrNull { starts[it] <= at && (at < starts[it + 1] || it == spans.lastIndex) })
        val hit = position?.let { spans[it] }
        val source =
            if (hit == null || position == null) block.sourceStart
            else
                (hit.value.sourceStart + (at - starts[position]).toUInt())
                    .coerceAtMost(hit.value.sourceEnd)
        return (if (glyph != null || near) hit else null) to source
    }
    fun report(point: Offset, count: Int) {
        // An inline image takes its own taps.
        if (layout?.placeholderRects?.any { it?.contains(point) == true } == true) return
        val (hit, source) = hit(point, count == 2) ?: return
        if (count == 2) context.anchor.windowY = top + point.y
        context.dispatch(Action.ReaderTapped(block.id, hit?.index?.toUInt(), source, count.toUInt()))
    }
    // A press on a link is the core's: a long press opens its sheet. Elsewhere the text selects.
    val held: (Offset, Boolean) -> Boolean = { point, fire ->
        val (span, source) = hit(point, false) ?: (null to 0u)
        val link = span != null && span.index !in images && followable(span.value.role)
        if (link && fire)
            context.dispatch(Action.ReaderLongPressed(block.id, span!!.index.toUInt(), source))
        link
    }
    val actions =
        remember(spans, context.editLabel) {
            spans
                .filter { (_, span) -> followable(span.role) }
                .map { (index, span) ->
                    CustomAccessibilityAction(span.text) {
                        context.dispatch(
                            Action.ReaderTapped(block.id, index.toUInt(), span.sourceStart, 1u)
                        )
                        true
                    }
                } +
                listOfNotNull(
                    context.editLabel?.let { label ->
                        CustomAccessibilityAction(label) {
                            context.dispatch(
                                Action.ReaderTapped(block.id, null, block.sourceStart, 2u)
                            )
                            true
                        }
                    }
                )
        }
    val density = LocalDensity.current
    val inline =
        images.mapKeys { (index, _) -> inlineKey(index) }
            .mapValues { (key, image) ->
                val index = key.removePrefix(INLINE).toInt()
                val span = spans.first { it.index == index }
                InlineTextContent(
                    with(density) {
                        Placeholder(
                            image.size.width.toSp(),
                            image.size.height.toSp(),
                            PlaceholderVerticalAlign.TextBottom,
                        )
                    }
                ) {
                    ReaderImage(block, index, span.value, context, image.picture, Modifier.fillMaxSize())
                }
            }
    // The gesture's key: one press survives the recomposition it causes.
    val heldNow by rememberUpdatedState(held)
    val stableHeld = remember { { point: Offset, fire: Boolean -> heldNow(point, fire) } }
    // While a finger is on a link the text is not selectable: the selection's long press, which
    // fires on a still finger whatever is consumed, cannot start under the link sheet.
    var onLink by remember { mutableStateOf(false) }
    Box(
        modifier
            .onGloballyPositioned { top = it.positionInWindow().y }
            .readerTaps(
                context.editable,
                stableHeld,
                linkPressed = { onLink = it },
                tapped = ::report,
            ),
        propagateMinConstraints = true,
    ) {
        val shown: @Composable () -> Unit = {
            Text(
                text,
                Modifier.semantics { customActions = actions },
                style = style,
                inlineContent = inline,
                onTextLayout = { layout = it },
            )
        }
        if (onLink) DisableSelection(shown) else shown()
    }
}

private const val INLINE = "image:"

private fun inlineKey(index: Int) = INLINE + index

/** An image drawn in its line of text: what it shows and the room it takes there. */
private class InlineImage(val picture: Picture, val size: Size)

private fun IndexedValue<ReaderSpan>.isImage() = value.role == SpanRole.IMAGE

/**
 * Text with the images it holds. An image among words is drawn in their line, as on iOS and the
 * desktop: at its size up to the text's width, its bottom on the line's, the text flowing around
 * it (S2 review). Images alone in their block each take a line of their own. Each reports its
 * span's index.
 */
@Composable
private fun ReaderRuns(
    block: ReaderBlock,
    spans: List<IndexedValue<ReaderSpan>>,
    context: ReaderContext,
    style: TextStyle,
    modifier: Modifier = Modifier,
) {
    if (spans.none { it.isImage() }) {
        ReaderText(block, spans, context, style, modifier)
        return
    }
    if (spans.any { !it.isImage() && it.value.text.isNotBlank() }) {
        InlineRuns(block, spans, context, style, modifier)
        return
    }
    val runs =
        remember(spans) {
            buildList<List<IndexedValue<ReaderSpan>>> {
                var text = mutableListOf<IndexedValue<ReaderSpan>>()
                for (span in spans) {
                    if (!span.isImage()) {
                        text += span
                        continue
                    }
                    if (text.any { it.value.text.isNotBlank() }) add(text)
                    text = mutableListOf()
                    add(listOf(span))
                }
                if (text.any { it.value.text.isNotBlank() }) add(text)
            }
        }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (run in runs) {
            val first = run.first()
            if (first.isImage()) {
                val picture = rememberPicture(first.value.file, context)
                ReaderImage(block, first.index, first.value, context, picture)
            } else ReaderText(block, run, context, style, Modifier.fillMaxWidth())
        }
    }
}

/**
 * Words and images in one text. An image takes its own size, scaled down to the text's width; its
 * room is a line's height while it loads. One that cannot be shown keeps its alternative text in
 * the line, as a chip.
 */
@Composable
private fun InlineRuns(
    block: ReaderBlock,
    spans: List<IndexedValue<ReaderSpan>>,
    context: ReaderContext,
    style: TextStyle,
    modifier: Modifier,
) {
    val density = LocalDensity.current
    val line = with(density) { style.lineHeight.toPx() }
    BoxWithConstraints(modifier) {
        val width = constraints.maxWidth.toFloat()
        val images = mutableMapOf<Int, InlineImage>()
        for (span in spans) {
            if (!span.isImage()) continue
            val picture = rememberPicture(span.value.file, context)
            val size =
                when (picture) {
                    Picture.Loading -> Size(line, line)
                    // Its alternative text, a word of the line like the others.
                    Picture.Missing -> null
                    is Picture.Ready -> {
                        val natural =
                            Size(picture.bitmap.width.toFloat(), picture.bitmap.height.toFloat())
                        if (natural.width <= width) natural
                        else Size(width, natural.height * width / natural.width)
                    }
                }
            if (size != null) images[span.index] = InlineImage(picture, size)
        }
        ReaderText(block, spans, context, style, Modifier.fillMaxWidth(), images)
    }
}

/** The reading style of a block: headings in the headings font, as on the desktop. */
@Composable
private fun blockStyle(block: ReaderBlock): TextStyle {
    val heading = block.kind == ReaderBlockKind.HEADING
    // A heading is the body size scaled by the theme's heading scale (`ThemeView.headingScale`).
    val size =
        when (block.kind) {
            ReaderBlockKind.HEADING -> headingSize(block.level.toInt(), 16.sp)
            ReaderBlockKind.CODE -> 14.sp
            ReaderBlockKind.PARAGRAPH,
            ReaderBlockKind.LIST_ITEM,
            ReaderBlockKind.RULE,
            ReaderBlockKind.TABLE,
            ReaderBlockKind.IMAGE -> 16.sp
        }
    return TextStyle(
        color = colors.fg,
        fontFamily =
            when (block.kind) {
                ReaderBlockKind.HEADING -> fonts.headings
                ReaderBlockKind.CODE -> fonts.code
                ReaderBlockKind.PARAGRAPH,
                ReaderBlockKind.LIST_ITEM,
                ReaderBlockKind.RULE,
                ReaderBlockKind.TABLE,
                ReaderBlockKind.IMAGE -> fonts.reading
            },
        fontSize = size,
        lineHeight = size * 1.5,
        fontWeight = if (heading) FontWeight.SemiBold else FontWeight.Normal,
    )
}

/** A block of the note, inside the quotes it sits in. */
@Composable
internal fun ReaderBlockView(block: ReaderBlock, context: ReaderContext) {
    val depth = block.quoteDepth.toInt()
    if (depth == 0) {
        BlockBody(block, context)
        return
    }
    // The bars are drawn behind the block, not measured: asking a table or an inline image (both
    // BoxWithConstraints) for its intrinsic height crashes Compose.
    val bar = colors.hairline
    Box(
        Modifier.fillMaxWidth()
            .drawBehind {
                val step = 13.dp.toPx()
                val width = 3.dp.toPx()
                val radius = CornerRadius(2.dp.toPx())
                repeat(depth) { level ->
                    drawRoundRect(bar, Offset(level * step, 0f), Size(width, size.height), radius)
                }
            }
            .padding(start = 13.dp * depth)
    ) {
        BlockBody(block, context)
    }
}

@Composable
private fun BlockBody(block: ReaderBlock, context: ReaderContext) {
    val spans = remember(block) { block.spans.withIndex().toList() }
    when (block.kind) {
        ReaderBlockKind.HEADING,
        ReaderBlockKind.PARAGRAPH ->
            ReaderRuns(block, spans, context, blockStyle(block), Modifier.fillMaxWidth())
        ReaderBlockKind.LIST_ITEM -> ListItem(block, spans, context)
        ReaderBlockKind.CODE ->
            Box(
                Modifier.fillMaxWidth()
                    .background(colors.fg.copy(alpha = .05f), RoundedCornerShape(8.dp))
                    .horizontalScroll(rememberScrollState())
                    .padding(10.dp)
            ) {
                ReaderText(block, spans, context, blockStyle(block))
            }
        ReaderBlockKind.RULE -> HorizontalDivider(Modifier.padding(vertical = 4.dp), color = colors.hairline)
        ReaderBlockKind.TABLE -> Table(block, spans, context)
        ReaderBlockKind.IMAGE -> ReaderRuns(block, spans, context, blockStyle(block))
    }
}

/** A list item: its checkbox (a task), number or bullet, indented by its depth. */
@Composable
private fun ListItem(block: ReaderBlock, spans: List<IndexedValue<ReaderSpan>>, context: ReaderContext) {
    val style = blockStyle(block)
    val label = remember(spans) { spans.joinToString("") { it.value.text } }
    Row(
        Modifier.fillMaxWidth().padding(start = (block.level.toInt() * 16).dp),
        verticalAlignment = Alignment.Top,
    ) {
        val task = block.task
        val number = block.number
        if (task != null) {
            TaskCheckbox(task, context.reader.tasksEnabled, label) {
                context.dispatch(Action.ReaderCheckboxTapped(block.id))
            }
            ReaderRuns(block, spans, context, style, taskLabelAlignment().fillMaxWidth())
            return@Row
        }
        val lineHeight = with(LocalDensity.current) { style.lineHeight.toDp() }
        if (number != null) {
            val marker = remember(number) { buildString { append(number); append('.') } }
            Text(
                marker,
                Modifier.widthIn(min = 24.dp).padding(end = 6.dp),
                style = style.copy(color = colors.muted),
            )
        } else Bullet(lineHeight)
        ReaderRuns(block, spans, context, style, Modifier.weight(1f))
    }
}

/** A bullet, centred on the first line. */
@Composable
private fun Bullet(lineHeight: Dp) {
    val tint = colors.muted
    Canvas(Modifier.width(24.dp).height(lineHeight)) {
        drawCircle(tint, radius = 2.5.dp.toPx(), center = Offset(8.dp.toPx(), size.height / 2))
    }
}

/**
 * A table: hairline rules, a bold header row, cells as wide as the screen allows and at least
 * 136 dp; a wide table scrolls inside itself, and the drawer gesture leaves it alone.
 */
@Composable
private fun Table(block: ReaderBlock, spans: List<IndexedValue<ReaderSpan>>, context: ReaderContext) {
    val rows =
        remember(spans) {
            spans.groupBy { it.value.row }.toSortedMap().values.map { row ->
                row.groupBy { it.value.column }.toSortedMap()
            }
        }
    val columns = rows.maxOfOrNull { row -> (row.keys.maxOrNull()?.toInt() ?: 0) + 1 } ?: 1
    val style = blockStyle(block)
    DisposableEffect(block.id) { onDispose { context.tableBounds(block.id.toInt(), null) } }
    BoxWithConstraints(
        Modifier.fillMaxWidth().onGloballyPositioned {
            context.tableBounds(block.id.toInt(), it.boundsInRoot())
        }
    ) {
        val cellWidth = maxOf(136.dp, maxWidth / columns)
        Column(Modifier.horizontalScroll(rememberScrollState())) {
            rows.forEachIndexed { index, row ->
                Row(Modifier.height(IntrinsicSize.Min)) {
                    for (column in 0 until columns) {
                        Box(
                            Modifier.width(cellWidth)
                                .fillMaxHeight()
                                .border(.5.dp, colors.hairline)
                                .padding(6.dp)
                        ) {
                            row[column.toUInt()]?.let { cell ->
                                ReaderText(
                                    block,
                                    cell,
                                    context,
                                    if (index == 0) style.copy(fontWeight = FontWeight.Bold)
                                    else style,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/** What an image span shows while its bytes load, and after. */
private sealed interface Picture {
    data object Loading : Picture

    data object Missing : Picture

    class Ready(val bitmap: Bitmap) : Picture
}

/**
 * An image of the vault, at its natural size up to the content width; its alternative text when
 * it is no file of the vault or cannot be read. Its bytes come from the old loader until S9C.
 */
@Composable
private fun rememberPicture(file: String?, context: ReaderContext): Picture {
    val picture by
        produceState<Picture>(Picture.Loading, file) {
            val loaded =
                try {
                    file?.let { context.loadImage(it) }?.let { Picture.Ready(it) } ?: Picture.Missing
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (_: Exception) {
                    Picture.Missing
                }
            // Written on the UI thread: where effects run unconfined (the Compose test rule), the
            // loader resumes on the IO thread that read the file, and a write from there could be
            // left out of the next recomposition, leaving the image a blank spacer.
            withContext(Dispatchers.Main) { value = loaded }
        }
    return picture
}

@Composable
private fun ReaderImage(
    block: ReaderBlock,
    index: Int,
    span: ReaderSpan,
    context: ReaderContext,
    picture: Picture,
    modifier: Modifier = Modifier,
) {
    val file = span.file
    val open = { context.dispatch(Action.ReaderTapped(block.id, index.toUInt(), span.sourceStart, 1u)) }
    val taps =
        // One tap shows the image (the core opens its file), two edit at it. TalkBack names the
        // tap with the core's words, on an image of the vault only.
        Modifier.readerTaps(context.editable) { _, count ->
            context.dispatch(
                Action.ReaderTapped(block.id, index.toUInt(), span.sourceStart, count.toUInt())
            )
        }
            .then(
                if (file == null) Modifier
                else
                    Modifier.semantics {
                        onClick(label = context.reader.imageAction) {
                            open()
                            true
                        }
                    }
            )
    when (val shown = picture) {
        Picture.Loading -> Spacer(modifier.height(24.dp))
        Picture.Missing ->
            Text(
                span.text.ifEmpty { file.orEmpty() },
                modifier.then(taps).background(colors.hairline, RoundedCornerShape(8.dp))
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                color = colors.muted,
                fontSize = 14.sp,
            )
        is Picture.Ready ->
            Image(
                shown.bitmap.asImageBitmap(),
                span.text.ifEmpty { null },
                modifier.then(taps).widthIn(max = 680.dp),
            )
    }
}
