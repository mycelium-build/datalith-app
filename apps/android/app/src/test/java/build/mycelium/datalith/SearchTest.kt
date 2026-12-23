package build.mycelium.datalith

import build.mycelium.datalith.core.*
import org.junit.Assert.assertEquals
import org.junit.Test

class SearchTest {
    @Test fun fuzzyMatchUsesUtf16SnippetAndAccountsForProperties() {
        val item = Entry("Example.md", "", "Example", "note", false, true)
        val hit = RankedHit(item, 1.25f, "🌳 garden", listOf(MatchRange(3u, 9u)))
        fun paragraph(value: String) = Paragraph(0u, "", listOf(Run(value, false, false, false, null)), false)
        val reading = Reading(listOf(Property("tags", "plants")), listOf(paragraph("Intro"), paragraph("Garden path")))
        assertEquals(3, passageIndex(hit, "gardn", reading, null))
        assertEquals(0, passageIndex(hit.copy(highlights = emptyList()), "example", reading, null))
    }
}
