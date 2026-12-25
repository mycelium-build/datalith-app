package build.mycelium.datalith

import build.mycelium.datalith.core.Entry
import org.junit.Assert.assertEquals
import org.junit.Test

class TreeTest {
    private val dir = Entry("formats", "", "formats", "folder", true, false)
    private val nested = Entry("formats/base", "formats", "base", "folder", true, false)
    private val note = Entry("formats/base/Graph.md", nested.path, "Graph", "note", false, true)
    private val root = Entry("Welcome.md", "", "Welcome", "note", false, true)
    private val entries = listOf(nested, dir, note, root)

    @Test fun collapsedAncestorHidesExpandedDescendants() {
        assertEquals(listOf(dir, root), visibleEntries(entries, setOf(nested.path)))
    }

    @Test fun expandedFoldersShowTheirChildrenBeforeTheNextSibling() {
        assertEquals(listOf(dir, nested, note, root), visibleEntries(entries, setOf(dir.path, nested.path)))
    }
}
