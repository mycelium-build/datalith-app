package build.mycelium.datalith

import org.junit.Assert.*
import org.junit.Test

class FolderTest {
    @Test fun resolvesOnlyMovedDescendantsInParentOrder() {
        val ids = mutableMapOf("A/B/N.md" to 3, "A/B" to 2, "A" to 1, "AA" to 4, "AA/Other.md" to 5)
        val queries = mutableListOf<String>()
        ids.relocate("A", "C", 10) { path ->
            queries.add(path)
            ids.getValue(path.substringBeforeLast('/')) + 1
        }
        assertEquals(listOf("C/B", "C/B/N.md"), queries)
        assertEquals(mapOf("C" to 10, "C/B" to 11, "C/B/N.md" to 12, "AA" to 4, "AA/Other.md" to 5), ids)
        ids.relocate("C/B/N.md", "C/N.md", 13) { error("unexpected lookup") }
        assertEquals(13, ids["C/N.md"])
    }
}
