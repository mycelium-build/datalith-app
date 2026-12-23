package build.mycelium.datalith

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import build.mycelium.datalith.core.Paragraph
import build.mycelium.datalith.core.Reading
import build.mycelium.datalith.core.TextKey

fun LazyListScope.note(vault: Vault, reading: Reading, highlighted: Int?) {
    val margin = Tokens.space4 + Tokens.space1
    if (reading.properties.isNotEmpty()) item {
        Column(Modifier.passage(highlighted == 1).fillMaxWidth().padding(horizontal = margin, vertical = Tokens.space2)
            .background(rgba(colors().surfaceSunken)).padding(horizontal = Tokens.space4)) {
            reading.properties.forEach { property ->
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).padding(vertical = Tokens.space3)) {
                    Text(property.name, Modifier.weight(1f), style = LocalFonts.current.body(15), color = rgba(colors().textMuted))
                    Text(property.value, Modifier.weight(1.5f), style = LocalFonts.current.body(15),
                        textAlign = androidx.compose.ui.text.style.TextAlign.End)
                }
            }
        }
    }
    val headers = if (reading.properties.isEmpty()) 1 else 2
    itemsIndexed(reading.paragraphs) { index, paragraph ->
        val fonts = LocalFonts.current
        val style = if (paragraph.heading > 0u) fonts.title(paragraph.heading.toInt(), fonts.serifHeadings)
            else fonts.body(role = TextKey.READING)
        Text(formatted(vault, paragraph), style = style, modifier = Modifier.passage(highlighted == index + headers).fillMaxWidth()
            .padding(horizontal = margin, vertical = Tokens.space2)
            .then(if (paragraph.code) Modifier.background(rgba(colors().surfaceSunken)).padding(Tokens.space3) else Modifier))
    }
}

@Composable
private fun formatted(vault: Vault, paragraph: Paragraph): AnnotatedString {
    val fonts = LocalFonts.current
    val palette = colors()
    val links = TextLinkStyles(SpanStyle(color = rgba(palette.textLink), textDecoration = TextDecoration.Underline))
    return buildAnnotatedString {
        append(paragraph.prefix)
        paragraph.runs.forEach { run ->
            withStyle(SpanStyle(
                fontWeight = if (run.strong) FontWeight.Bold else null,
                fontStyle = if (run.emphasis) FontStyle.Italic else null,
                fontFamily = if (run.code) fonts.family(TextKey.CODE) else null,
                fontFeatureSettings = if (run.code) "liga off" else null,
                background = if (run.code) rgba(palette.surfaceSunken) else Color.Unspecified,
            )) {
                val url = run.link
                when {
                    url == null -> append(run.value)
                    url.startsWith("https://") || url.startsWith("http://") ->
                        withLink(LinkAnnotation.Url(url, links)) { append(run.value) }
                    else -> withLink(LinkAnnotation.Clickable(url, links) { vault.follow(url) }) { append(run.value) }
                }
            }
        }
    }
}
