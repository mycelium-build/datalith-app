package build.mycelium.datalith

import build.mycelium.datalith.core.Footnote
import org.junit.Assert.*
import org.junit.Test

class FootnoteTest {
    @Test fun aRepeatedCallReturnsToTheExactViewAndDefaultsToTheFirstTableCall() {
        val call = Footnote(1u, false)
        val definition = Footnote(1u, true)
        val runs = listOf(Inline("¹", footnote = call))
        val links = FootnoteLinks(listOf(
            Line(table = listOf(listOf(runs))),
            Line(runs),
            Line(listOf(Inline("1. ", footnote = definition))),
        ))
        val origin = ReadingPlace(2, 73)
        assertEquals(ReadingPlace(1, -32), links.follow(definition, origin, 32))
        assertEquals(ReadingPlace(3, -32), links.follow(call, origin, 32))
        assertEquals(origin, links.follow(definition, ReadingPlace(3, 0), 32))
    }

    @Test fun editingReturnsToTheContainingSourceRangeEvenAfterDefinitionsMove() {
        val lines = listOf(Line(start = 10, end = 50), Line(start = 60, end = 80),
            Line(start = 0, end = 8), Line(start = 21, end = 34))
        assertEquals(2, lines.paragraphAt(3))
        assertEquals(3, lines.paragraphAt(23))
        assertEquals(0, lines.paragraphAt(34))
        assertEquals(1, lines.paragraphAt(81))
    }
}
