package build.mycelium.datalith

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.runtime.*
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import build.mycelium.datalith.core.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal data class Anchor(val offset: Int, val y: Int)

internal class Passage {
    var entry: Anchor? = null
    var exit: Anchor? = null

    fun enter(state: LazyListState, blocks: List<NoteBlock>, headers: Int, padding: Int): Int {
        val info = state.layoutInfo
        val body = info.visibleItemsInfo.filter { it.index >= headers }
        val visible = body.firstOrNull {
            it.offset >= info.viewportStartOffset && it.offset + it.size <= info.viewportEndOffset
        } ?: body.firstOrNull()
        val block = visible?.let { blocks.getOrNull(it.index - headers) }
        val start = block?.sourceStart?.toInt() ?: 0
        val y = if (visible == null) 0 else visible.offset - info.viewportStartOffset + padding
        entry = Anchor(start, y)
        exit = null
        return start
    }

    fun track(layout: TextLayoutResult, cursor: Int, scroll: Int, height: Int, blocks: List<NoteBlock>) {
        val caret = layout.getCursorRect(cursor)
        val position = if (caret.top >= scroll && caret.bottom <= scroll + height) cursor
            else layout.getLineStart(layout.getLineForVerticalPosition(scroll.toFloat()))
        val block = blocks.lastOrNull { it.sourceStart.toInt() <= position }
        val offset = block?.sourceStart?.toInt() ?: position
        val y = layout.getCursorRect(offset).top.roundToInt() - scroll
        exit = Anchor(offset, y)
    }

    suspend fun leave(state: LazyListState, blocks: List<NoteBlock>, headers: Int, padding: Int) {
        val anchor = exit ?: entry ?: return
        val index = blocks.indexOfLast { it.sourceStart.toInt() <= anchor.offset }
        if (index >= 0) state.scrollToItem(headers + index, padding - state.layoutInfo.viewportStartOffset - anchor.y)
        entry = null
        exit = null
    }
}

internal fun ReaderModel.bodyBlocks() = blocks.flatMap { block ->
    when (val item = block.content) {
        is BlockContent.Items, is BlockContent.Item, is BlockContent.Quote -> emptyList()
        is BlockContent.Table -> List(item.rows.size + 1) { block }
        else -> listOf(block)
    }
}

@Composable
internal fun sourceModel(vault: Vault, source: String): ReaderModel? {
    val index = vault.catalog ?: return null
    val current = vault.current?.takeIf { it.icon == "note" } ?: return null
    return key(index, current.path, source, vault.generation) {
        produceState<ReaderModel?>(null) {
            value = withContext(Dispatchers.Default) { index.reader(current.path, source) }
        }.value
    }
}

@Composable
internal fun styledSource(source: String, model: ReaderModel?): OutputTransformation? {
    if (model == null) return null
    val fonts = LocalFonts.current
    val first = fonts.title(1, fonts.serifHeadings).toSpanStyle()
    val heading = fonts.title(2, fonts.serifHeadings).toSpanStyle()
    val muted = SpanStyle(color = rgba(colors().textMuted))
    val code = SpanStyle(fontFamily = fonts.family(TextKey.CODE), background = rgba(colors().surfaceSunken))
    val link = SpanStyle(color = rgba(colors().textLink))
    return remember(model, first, heading, muted, code, link) {
        OutputTransformation {
            if (asCharSequence().toString() != source) return@OutputTransformation
            for (block in model.blocks) {
                val start = block.sourceStart.toInt()
                val end = block.sourceEnd.toInt()
                val spans = when (val content = block.content) {
                    is BlockContent.Heading -> {
                        addStyle(if (content.level == 1u) first else heading, start, end)
                        content.spans
                    }
                    is BlockContent.Paragraph -> content.spans
                    is BlockContent.Code -> { addStyle(code, start, end); continue }
                    is BlockContent.Table -> content.headers.flatten() + content.rows.flatten().flatten()
                    else -> continue
                }
                var last = start
                spans.forEach { span ->
                    val from = span.sourceStart.toInt()
                    val to = span.sourceEnd.toInt()
                    if (last < from) addStyle(muted, last, from)
                    if (span.link != null) addStyle(link, from, to)
                    for (style in span.styles) addStyle(when (style) {
                        InlineStyle.CODE -> code
                        InlineStyle.STRONG -> SpanStyle(fontWeight = FontWeight.Bold)
                        InlineStyle.EMPHASIS -> SpanStyle(fontStyle = FontStyle.Italic)
                    }, from, to)
                    last = to
                }
                if (last < end) addStyle(muted, last, end)
            }
        }
    }
}
