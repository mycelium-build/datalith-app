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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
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
import build.mycelium.datalith.native.shell.TaskCheckbox
import build.mycelium.datalith.native.shell.taskLabelAlignment
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// The registry of ReaderBlockKind (architecture §12.7): how each kind of block of a note in
// reading is drawn, and what a tap on it reports. A new kind fails this build until it is drawn.
//
// Taps (spec §5.13): one tap reports where it landed and the core follows a link or does nothing;
// two taps report it with a count of 2 and the core edits there. A long press is the selection
// container's: it selects the text and offers Copy.

/** What a block needs from the reader around it. */
internal class ReaderContext(
    val reader: ReaderView,
    val dispatch: (Action) -> Unit,
    /** TalkBack's name for editing at a block (the bar's Edit), when the note can be edited. */
    val editLabel: String?,
    val loadImage: suspend (String) -> Bitmap?,
    val tableBounds: (Int, Rect?) -> Unit,
    val anchor: TapAnchor,
) {
    /** Two taps mean something: the vault is writable. */
    val editable
        get() = reader.tasksEnabled
}

/**
 * One and two taps where they land, in this node's coordinates. One tap is reported at once when
 * two taps mean nothing ([double] false), else once the double-tap time has passed. A long press
 * or a drag (the selection's, the scroll's) is never a tap, and nothing is consumed.
 */
internal fun Modifier.readerTaps(double: Boolean, tapped: (Offset, Int) -> Unit): Modifier =
    pointerInput(double) {
        coroutineScope {
            var pending: Job? = null
            var lastUp = 0L
            var lastAt = Offset.Zero
            awaitEachGesture {
                // Seen in the Initial pass: the selection container under this modifier takes the
                // Main pass's events of a tap for itself.
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                val up =
                    withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                        var lifted: PointerInputChange? = null
                        while (lifted == null) {
                            val changes = awaitPointerEvent(PointerEventPass.Initial).changes
                            val change = changes.singleOrNull { it.id == down.id } ?: break
                            val travel = (change.position - down.position).getDistance()
                            if (travel > viewConfiguration.touchSlop) break
                            if (!change.pressed) lifted = change
                        }
                        lifted
                    } ?: return@awaitEachGesture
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
) {
    val palette = colors
    val code = fonts.code
    val text: AnnotatedString =
        remember(spans, palette, code) {
            buildAnnotatedString {
                for ((_, span) in spans) withStyle(spanStyle(span, palette, code)) {
                    append(span.text)
                }
            }
        }
    // Where each span starts in the text.
    val starts =
        remember(spans) { spans.runningFold(0) { at, (_, span) -> at + span.text.length } }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var top by remember { mutableFloatStateOf(0f) }
    fun report(point: Offset, count: Int) {
        val result = layout ?: return
        if (count == 2) context.anchor.windowY = top + point.y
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
        val span = if (glyph != null || count == 2) hit?.index?.toUInt() else null
        context.dispatch(Action.ReaderTapped(block.id, span, source, count.toUInt()))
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
    Text(
        text,
        modifier
            .onGloballyPositioned { top = it.positionInWindow().y }
            .semantics { customActions = actions }
            .readerTaps(context.editable, ::report),
        style = style,
        onTextLayout = { layout = it },
    )
}

private fun IndexedValue<ReaderSpan>.isImage() = value.role == SpanRole.IMAGE

/** The reading style of a block: headings in the headings font, as on the desktop. */
@Composable
private fun blockStyle(block: ReaderBlock): TextStyle {
    val heading = block.kind == ReaderBlockKind.HEADING
    val size =
        when (block.kind) {
            ReaderBlockKind.HEADING ->
                if (block.level == 1u) 28 else if (block.level == 2u) 22 else 18
            ReaderBlockKind.CODE -> 14
            ReaderBlockKind.PARAGRAPH,
            ReaderBlockKind.LIST_ITEM,
            ReaderBlockKind.RULE,
            ReaderBlockKind.TABLE,
            ReaderBlockKind.IMAGE -> 16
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
        fontSize = size.sp,
        lineHeight = (size * 1.5).sp,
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
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
        repeat(depth) {
            Box(
                Modifier.padding(end = 10.dp)
                    .width(3.dp)
                    .fillMaxHeight()
                    .background(colors.hairline, RoundedCornerShape(2.dp))
            )
        }
        Box(Modifier.weight(1f)) { BlockBody(block, context) }
    }
}

@Composable
private fun BlockBody(block: ReaderBlock, context: ReaderContext) {
    val spans = remember(block) { block.spans.withIndex().toList() }
    when (block.kind) {
        ReaderBlockKind.HEADING,
        ReaderBlockKind.PARAGRAPH ->
            ReaderText(block, spans, context, blockStyle(block), Modifier.fillMaxWidth())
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
        ReaderBlockKind.IMAGE ->
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                for (span in spans) {
                    if (span.isImage()) ReaderImage(block, span.value, context)
                    else ReaderText(block, listOf(span), context, blockStyle(block))
                }
            }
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
            ReaderText(block, spans, context, style, taskLabelAlignment().fillMaxWidth())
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
        ReaderText(block, spans, context, style, Modifier.weight(1f))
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
private fun ReaderImage(block: ReaderBlock, span: ReaderSpan, context: ReaderContext) {
    val file = span.file
    val picture by
        produceState<Picture>(Picture.Loading, file) {
            value =
                try {
                    file?.let { context.loadImage(it) }?.let { Picture.Ready(it) } ?: Picture.Missing
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (_: Exception) {
                    Picture.Missing
                }
        }
    val taps =
        Modifier.readerTaps(context.editable) { _, count ->
            context.dispatch(Action.ReaderTapped(block.id, null, span.sourceStart, count.toUInt()))
        }
    when (val shown = picture) {
        Picture.Loading -> Spacer(Modifier.height(24.dp))
        Picture.Missing ->
            Text(
                span.text.ifEmpty { file.orEmpty() },
                taps.background(colors.hairline, RoundedCornerShape(8.dp))
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                color = colors.muted,
                fontSize = 14.sp,
            )
        is Picture.Ready ->
            Image(
                shown.bitmap.asImageBitmap(),
                span.text.ifEmpty { null },
                taps.widthIn(max = 680.dp),
            )
    }
}
