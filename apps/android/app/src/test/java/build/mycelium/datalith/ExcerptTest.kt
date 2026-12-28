package build.mycelium.datalith

import androidx.compose.ui.text.*
import org.junit.Assert.*
import org.junit.Test

class ExcerptTest {
    @Test fun preservesLiteralsAndTheHighlightedLinkDestination() {
        val price = "Price -120 and 2**10 > 8, #budget. Before a --- break."
        val raw = buildAnnotatedString {
            append("$price **More** [Park](https://")
            withStyle(SpanStyle()) { append("fernway") }
            append(")")
        }
        val excerpt = readableExcerpt(raw, false)
        assertEquals("$price More Park https://fernway", excerpt.text)
        val hit = excerpt.spanStyles.single()
        assertEquals("fernway", excerpt.text.substring(hit.start, hit.end))
    }
}
