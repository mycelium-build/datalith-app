package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import build.mycelium.datalith.core.*
import build.mycelium.datalith.core.Checkbox as Check

internal val ReaderModel.hasProperties get() = properties.isNotEmpty() || propertyError != null

internal data class BodyRow(
    val content: BlockContent, val indent: Int, val quote: Boolean, val callout: Boolean,
    val marker: String?, val check: Check?, val start: Int, val end: Int,
)

internal fun ReaderModel.rows(): List<BodyRow> = buildList {
    val parents = mutableListOf<BlockContent>()
    val numbers = mutableMapOf<Int, ULong?>()
    var marker: String? = null
    var check: Check? = null
    for (block in blocks) {
        val depth = block.depth.toInt()
        while (parents.size > depth) parents.removeAt(parents.lastIndex)
        when (val item = block.content) {
            is BlockContent.Items -> {
                numbers[depth] = item.start
                parents.add(item)
            }
            is BlockContent.Item -> {
                val number = numbers[depth - 1]
                check = item.checkbox
                marker = if (number == null) "•" else "$number."
                if (number != null) numbers[depth - 1] = number + 1u
                parents.add(item)
            }
            is BlockContent.Quote -> parents.add(item)
            else -> {
                val quotes = parents.filterIsInstance<BlockContent.Quote>()
                val indent = parents.count { it is BlockContent.Item } - if (marker == null) 0 else 1
                add(BodyRow(item, indent.coerceIn(0, 6), quotes.isNotEmpty(),
                    quotes.any { it.callout != null }, marker, check, block.sourceStart.toInt(), block.sourceEnd.toInt()))
                marker = null
                check = null
            }
        }
    }
}

// The search excerpt model gives each table row a paragraph, the reader renders one table.
internal fun ReaderModel.readerIndex(paragraph: Int): Int {
    var remaining = paragraph
    bodyBlocks().forEachIndexed { index, block ->
        remaining -= 1 + ((block.content as? BlockContent.Table)?.rows?.size ?: 0)
        if (remaining < 0) return index
    }
    return 0
}

internal fun LazyListScope.structured(
    vault: Vault, source: String, model: ReaderModel, rows: List<BodyRow>, images: Images, tap: ReadingTap?,
) {
    val margin = Tokens.space4 + Tokens.space1
    if (model.hasProperties) item {
        Column(Modifier.fillMaxWidth().padding(horizontal = margin, vertical = Tokens.space2)
            .background(rgba(colors().surfaceSunken)).padding(Tokens.space4)) {
            model.propertyError?.let { Text(text(TextKey.PROPERTIES_ERROR) + "\n" + it) }
            var part = 0
            CompositionLocalProvider(LocalRow provides 1) {
            model.properties.forEach { property ->
                Text(marked(property.name, part++), style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
                property.values.forEach { value ->
                    val target = (value as? NoteValue.Link)?.destination
                    val label = value.labelText()
                    val current = part++
                    val link = target?.let { annotation(vault, it) }
                    SelectionContainer {
                        Text(marked(buildAnnotatedString {
                            if (property.list) append("• ")
                            if (link != null) withLink(link) { append(label) } else append(label)
                        }, current), Modifier.padding(bottom = Tokens.space2), style = LocalFonts.current.body(15))
                    }
                }
            }
        }
    }
    }
    if (rows.isEmpty()) item {
        Text(text(TextKey.EMPTY_MARKDOWN), Modifier.padding(margin), color = rgba(colors().textMuted))
    }
    val headers = if (model.hasProperties) 2 else 1
    itemsIndexed(rows) { index, row ->
        CompositionLocalProvider(LocalRow provides index + headers) {
        val palette = colors()
        val bar = rgba(if (row.callout) palette.accent else palette.textMuted)
        val quote = if (row.quote) Modifier.background(rgba(palette.surfaceSunken)).drawBehind {
            drawLine(bar, Offset.Zero, Offset(0f, size.height), Tokens.focusWidth.toPx())
        }.padding(horizontal = Tokens.space3) else Modifier
        Row(Modifier.fillMaxWidth()
            .padding(horizontal = margin).padding(start = (Tokens.space4 + Tokens.space1) * row.indent).then(quote)) {
            val check = row.check
            if (check != null) {
                val title = (row.content as? BlockContent.Paragraph)?.spans?.joinToString("") { it.value }.orEmpty()
                Checkbox(check.checked, {
                    toggleCheckbox(source, check.offset)?.let { next -> vault.transform(source, { next }) }
                }, Modifier.semantics { contentDescription = title }, enabled = vault.canEdit && !vault.busy)
            } else if (row.marker != null) {
                Text(row.marker, Modifier.padding(top = Tokens.space2, end = Tokens.space2), style = LocalFonts.current.body())
            }
            Column(Modifier.weight(1f).padding(vertical = Tokens.space2)) {
                val fonts = LocalFonts.current
                when (val content = row.content) {
                    is BlockContent.Heading -> RichText(vault, content.spans, images, fonts.title(content.level.toInt(), fonts.serifHeadings), tap)
                    is BlockContent.Paragraph -> RichText(vault, content.spans, images, fonts.body(role = TextKey.READING), tap)
                    is BlockContent.Table -> Table(vault, content, images, tap)
                    is BlockContent.Code -> {
                        Column(Modifier.fillMaxWidth().background(rgba(palette.surfaceSunken)).padding(Tokens.space3)) {
                            content.language?.let { Text(it, color = rgba(palette.textMuted), style = fonts.body(14)) }
                            val start = source.indexOf(content.value, row.start)
                            val code = buildAnnotatedString {
                                append(content.value)
                                if (start >= 0 && start + length <= row.end) addStringAnnotation("source", start.toString(), 0, length)
                            }
                            ReadingText(code, fonts.body(role = TextKey.CODE), tap)
                        }
                    }
                    BlockContent.Rule -> HorizontalDivider(color = rgba(palette.hairline))
                    else -> Unit
                }
            }
        }
    }
    }
}

@Composable
private fun Table(vault: Vault, table: BlockContent.Table, images: Images, tap: ReadingTap?) {
    val scroll = rememberScrollState()
    val color = rgba(colors().hairline)
    Column(Modifier.fillMaxWidth().reserveDrag(vault, scroll).horizontalScroll(scroll)) {
        var part = 0
        (listOf(table.headers) + table.rows).forEachIndexed { index, cells ->
            Row(Modifier.height(IntrinsicSize.Min)) {
                cells.forEach { spans ->
                    Column(Modifier.width(Tokens.measure / 4).fillMaxHeight().border(Tokens.borderWidth, color)
                        .padding(Tokens.space2)) {
                        val start = part
                        part += 1 + spans.count { it.media != null }
                        CompositionLocalProvider(LocalPart provides start) {
                        RichText(vault, spans, images, LocalFonts.current.body(15, TextKey.READING, index == 0),
                            tap.takeUnless { spans.any { it.link != null } })
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun annotation(vault: Vault, target: Destination): LinkAnnotation {
    val handler = LocalUriHandler.current
    val style = TextLinkStyles(SpanStyle(color = rgba(colors().textLink), textDecoration = TextDecoration.Underline))
    return LinkAnnotation.Clickable(target.toString(), style) {
        when (target) {
            is Destination.Local -> vault.entries.firstOrNull { it.path == target.path }?.let { vault.select(it) }
                ?: run { vault.error = text(TextKey.LINK_MISSING) + target.path }
            is Destination.External -> runCatching { handler.openUri(target.url) }
                .onFailure { vault.error = text(TextKey.UNAVAILABLE) }
            is Destination.Missing -> vault.error = text(TextKey.LINK_MISSING) + target.target
            is Destination.Failed -> vault.error = text(TextKey.UNAVAILABLE)
            is Destination.Loading -> vault.error = text(TextKey.STILL_LOADING)
        }
    }
}

@Composable
private fun RichText(vault: Vault, spans: List<NoteSpan>, images: Images, style: TextStyle, tap: ReadingTap?) {
    val fonts = LocalFonts.current
    val palette = colors()
    var part = LocalPart.current
    var builder = AnnotatedString.Builder()
    for (span in spans) {
        val media = span.media
        if (media != null) {
            val previous = builder.toAnnotatedString()
            if (previous.isNotEmpty()) ReadingText(previous, style, tap, part)
            part++
            builder = AnnotatedString.Builder()
            Media(vault, images, media, span.value)
            continue
        }
        val link = span.link?.let { annotation(vault, it) }
        val code = InlineStyle.CODE in span.styles
        builder.withStyle(SpanStyle(
            fontWeight = if (InlineStyle.STRONG in span.styles) FontWeight.Bold else null,
            fontStyle = if (InlineStyle.EMPHASIS in span.styles) FontStyle.Italic else null,
            fontFamily = if (code) fonts.family(TextKey.CODE) else null,
            background = if (code) rgba(palette.surfaceSunken) else Color.Unspecified,
        )) {
            if (link != null) withLink(link) { append(span.value) }
            else {
                val start = length
                append(span.value)
                if (tap != null && span.sourceEnd > span.sourceStart && length > start) {
                    addStringAnnotation("source", span.sourceStart.toString(), start, length)
                }
            }
        }
    }
    if (builder.length > 0) ReadingText(builder.toAnnotatedString(), style, tap, part)
}
