package build.mycelium.datalith

import build.mycelium.datalith.core.*

data class Inline(
    val value: String, val destination: Destination? = null, val target: String? = null,
    val styles: List<InlineStyle> = emptyList(), val start: Int? = null, val media: Boolean = false,
    val footnote: Footnote? = null,
) {
    val strong get() = InlineStyle.STRONG in styles
    val code get() = InlineStyle.CODE in styles
    val emphasis get() = InlineStyle.EMPHASIS in styles
    val path get() = (destination as? Destination.Local)?.path
    val link get() = if (media || destination == null) null else (destination as? Destination.External)?.url ?: target.orEmpty()
    val image get() = if (media) target.orEmpty() else null
}

private fun NoteSpan.inline() = Inline(value, media ?: link, target, styles, sourceStart.toInt(), media != null, footnote)
private fun NoteValue.inline() = when (this) {
    is NoteValue.Text -> Inline(value)
    is NoteValue.Numeric -> Inline(value)
    is NoteValue.Flag -> Inline(value.toString())
    is NoteValue.Link -> Inline(label, destination)
}

data class Field(val name: String, val items: List<Inline>)
data class Line(
    val runs: List<Inline> = emptyList(), val heading: UInt = 0u,
    val table: List<List<List<Inline>>> = emptyList(), val rule: Boolean = false, val code: Boolean = false,
    val start: Int = 0, val end: Int = 0,
    val prefix: String = "", val task: Checkbox? = null, val listDepth: UInt = 0u, val quoteDepth: Int = 0, val continuedQuotes: Int = 0,
)

class NoteLayout(model: ReaderModel) {
    val headings = model.headings
    val properties = model.properties.map { Field(it.name, it.values.map(NoteValue::inline)) }
    val propertyError = model.propertyError
    val paragraphs = lines(model.blocks)
    val firstFootnote = paragraphs.indexOfFirst { line -> line.runs.any { it.footnote?.definition == true } }
}

internal fun List<Line>.paragraphAt(offset: Int): Int? {
    val started = indices.filter { this[it].start <= offset }
    return started.filter { offset < this[it].end }.maxByOrNull { this[it].start }
        ?: started.maxWithOrNull(compareBy<Int> { this[it].end }.thenByDescending { this[it].start })
}

internal data class ReadingPlace(val item: Int, val offset: Int)

internal class FootnoteLinks(paragraphs: List<Line>) {
    private val definitions = mutableMapOf<UInt, Int>()
    private val firstCalls = mutableMapOf<UInt, Int>()
    private val returns = mutableMapOf<UInt, ReadingPlace>()

    init {
        paragraphs.forEachIndexed { index, line ->
            fun collect(runs: List<Inline>) {
                for (run in runs) {
                    val mark = run.footnote ?: continue
                    val items = if (mark.definition) definitions else firstCalls
                    items.putIfAbsent(mark.number, index + 1)
                }
            }
            collect(line.runs)
            line.table.forEach { row -> row.forEach(::collect) }
        }
    }

    fun follow(mark: Footnote, from: ReadingPlace, inset: Int): ReadingPlace? {
        val number = mark.number
        if (mark.definition) return returns[number] ?: firstCalls[number]?.let { ReadingPlace(it, -inset) }
        val destination = definitions[number] ?: return null
        returns[number] = from
        return ReadingPlace(destination, -inset)
    }
}

private class ListLevel(var number: ULong?) {
    fun marker(): String {
        val n = number ?: return "• "
        number = n + 1u
        return "$n. "
    }
}

private fun lines(blocks: List<NoteBlock>): List<Line> = buildList {
    val lists = mutableMapOf<UInt, ListLevel>()
    val quotes = mutableSetOf<UInt>()
    var continued = 0
    var prefix = ""
    var task: Checkbox? = null
    blocks.forEach { block ->
        val depth = block.depth
        lists.keys.removeAll { it >= depth }
        quotes.removeAll { it >= depth }
        continued = minOf(continued, quotes.size)
        when (val item = block.content) {
            is BlockContent.Items -> lists[depth] = ListLevel(item.start)
            is BlockContent.Quote -> quotes.add(depth)
            is BlockContent.Item -> {
                task = item.checkbox
                prefix = lists[depth - 1u]?.marker().orEmpty()
            }
            else -> {
                add(item.line(block.sourceStart).copy(prefix = prefix, task = task,
                    start = block.sourceStart.toInt(), end = block.sourceEnd.toInt(),
                    listDepth = lists.size.toUInt(), quoteDepth = quotes.size, continuedQuotes = continued))
                continued = quotes.size
                prefix = ""
                task = null
            }
        }
    }
}

private fun BlockContent.line(start: UInt) = when (this) {
    is BlockContent.Heading -> Line(spans.map(NoteSpan::inline), heading = level)
    is BlockContent.Paragraph -> Line(spans.map(NoteSpan::inline))
    is BlockContent.Table -> Line(table = (listOf(headers) + rows).map { row ->
        row.map { it.map(NoteSpan::inline) }
    })
    is BlockContent.Code -> Line(listOf(Inline(value, start = start.toInt())), code = true)
    BlockContent.Rule -> Line(rule = true)
    else -> error("Container is not a paragraph")
}
