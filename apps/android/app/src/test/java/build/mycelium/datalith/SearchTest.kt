package build.mycelium.datalith

import build.mycelium.datalith.core.*
import org.junit.Assert.*
import org.junit.Test

class SearchTest {
    @Test fun onlyLimitsOfferedByTheCatalogOverrideItsDefault() {
        val limits = SearchLimits(listOf(10, 25, 50, 100), 25)
        assertEquals(100, limits.selection("100"))
        assertEquals(25, limits.selection(null))
        assertEquals(25, limits.selection("75"))
    }

    @Test fun provisionalNamesGiveWayToCatalogOrderAndExcerpts() {
        val name = Entry("Coast.md", "", "Coast", "note", false, true)
        val text = Entry("Map.md", "", "Map", "note", false, true)
        val other = Entry("Coaster.md", "", "Coaster", "note", false, true)
        val files = listOf(name, text, other).associateBy { it.path }
        val hits = listOf(
            RankedHit(text, 3.2f, "the coast", listOf(MatchRange(4u, 9u)), 100u),
            RankedHit(name, 1.8f, "shore", emptyList(), 56u),
        )
        val partial = searchResults(files, hits, listOf(SearchRow(name), SearchRow(other)))
        assertEquals(listOf(name, other, text), partial.map { it.entry })
        val refreshed = searchResults(files, hits.take(1), partial)
        assertEquals(listOf(other, text), refreshed.map { it.entry })
        val final = searchResults(files, hits)
        assertEquals(hits, final.map { it.hit })
        assertEquals(Passage(text.path, "coa", "the coast", "coast"), final.first().passage("coa"))
    }

    @Test fun anImageOpensWithoutATextPassage() {
        val image = Entry("Coral.png", "", "Coral.png", "image", false, false)
        val hit = RankedHit(image, 1f, "", emptyList())
        val result = searchResults(mapOf(image.path to image), listOf(hit)).single()
        assertSame(hit, result.hit)
        assertNull(result.passage("coral"))
        assertNull(SearchRow(image).passage("coral"))
    }
}
