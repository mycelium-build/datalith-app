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

internal data class Anchor(val offset: Int, val y: Int, val baseline: Boolean = false)

internal fun String.validSourceRange(start: Int, end: Int): Boolean {
    fun boundary(i: Int) = i == 0 || i == length || !this[i].isLowSurrogate() || !this[i - 1].isHighSurrogate()
    return start >= 0 && start < end && end <= length && boundary(start) && boundary(end)
}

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
        val offset = block?.sourceStart?.toInt()?.takeIf { it in 0..layout.layoutInput.text.length } ?: position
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

internal fun ReaderModel.bodyBlocks() = blocks.filterNot {
    it.content is BlockContent.Items || it.content is BlockContent.Item || it.content is BlockContent.Quote
}

@Composable
internal fun sourceModel(vault: Vault, source: String): ReaderModel? {
    val index = vault.catalog ?: return null
    val current = vault.current?.takeIf { it.icon == "note" } ?: return null
    return key(index, current.path, source) {
        produceState<ReaderModel?>(null, vault.generation) {
            value = withContext(Dispatchers.Default) { index.reader(current.path, source) }
        }.value
    }
}

@Composable
internal fun styledSource(source: String, model: ReaderModel?, yaml: Boolean): OutputTransformation? {
    if (model == null && !yaml) return null
    val fonts = LocalFonts.current
    val first = fonts.title(1, fonts.serifHeadings).toSpanStyle()
    val heading = fonts.title(2, fonts.serifHeadings).toSpanStyle()
    val muted = SpanStyle(color = rgba(colors().textMuted))
    val code = SpanStyle(fontFamily = fonts.family(TextKey.CODE), background = rgba(colors().surfaceSunken))
    val link = SpanStyle(color = rgba(colors().textLink))
    return remember(source, model, first, heading, muted, code, link) {
        OutputTransformation {
            if (asCharSequence().toString() != source) return@OutputTransformation
            val limit = if (yaml) source.length else if (source.startsWith("---\n") || source.startsWith("---\r\n"))
                frontEnd.find(source, 4)?.range?.first ?: 0 else 0
            if (limit > 0) {
                val header = source.substring(0, limit)
                for (match in yamlKey.findAll(header)) {
                    val key = requireNotNull(match.groups[1]).range
                    addStyle(link, key.first, key.last + 1)
                }
                for (comment in yamlComment.findAll(header)) addStyle(muted, comment.range.first, comment.range.last + 1)
            }
            for (block in model?.blocks.orEmpty()) {
                val start = block.sourceStart.toInt()
                val end = block.sourceEnd.toInt()
                if (!source.validSourceRange(start, end)) continue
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
                    if (from < start || to > end || !source.validSourceRange(from, to)) return@forEach
                    if (last < from) addStyle(muted, last, from)
                    if (span.link != null) addStyle(link, from, to)
                    for (style in span.styles) addStyle(when (style) {
                        InlineStyle.CODE -> code
                        InlineStyle.STRONG -> SpanStyle(fontWeight = FontWeight.Bold)
                        InlineStyle.EMPHASIS -> SpanStyle(fontStyle = FontStyle.Italic)
                    }, from, to)
                    last = to
                }
                // Paragraph ranges include their line ending. A color on just that break paints nothing.
                if (last < end && (last until end).any { source[it] != '\n' && source[it] != '\r' }) {
                    addStyle(muted, last, end)
                }
            }
        }
    }
}

private val yamlKey = Regex("""(?m)^[ \t]*(?:-[ \t]+)?([^\s:#][^:\n\r]*?:)(?=\s|$)""")
private val yamlComment = Regex("""(?m)^[ \t]*#.*$""")
private val frontEnd = Regex("""(?m)^(?:---|\.\.\.)[ \t]*\r?$""")
